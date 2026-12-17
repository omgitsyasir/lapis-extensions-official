//! The stored settings format: the launcher's `DiscordSettings` keys and value shapes, in the
//! extension config (the defaults for all games, `config.schema.json`) and in each game's
//! settings (`game-settings.schema.json`; `{}` inherits everything).
//!
//! [`parse_layers`] reads both layers key by key into the internal [`Settings`] model,
//! tolerantly: unknown keys are ignored, and a value that does not map (wrong type, unknown
//! enum value, out of range, too long) counts as unset at that layer, so a bad game value
//! falls back to the config value, then to the default. `browsing` is read from the config
//! only, `applicationId` from the game only.

use serde_json::{Map, Value};

use super::settings::{Settings, SteamFields};
use super::settings_merge::MAX_TEMPLATE;
use super::settings_wire_values::{self as values, Clickable, SteamMode};

/// Every stored key, in the launcher's order.
pub const KEYS: [&str; 25] = [
    "enabled",
    "privacy",
    "rules",
    "hideAdult",
    "hideUnfocused",
    "idleHideMinutes",
    "memberList",
    "line1",
    "line2",
    "steamFields",
    "steamKeys",
    "unresolved",
    "fallbackText",
    "achievementFlashSeconds",
    "party",
    "timer",
    "largeImage",
    "largeImageText",
    "smallImage",
    "smallImageText",
    "clickable",
    "buttons",
    "name",
    "applicationId",
    "browsing",
];

/// Keys read from the config (the defaults) only.
pub const CONFIG_ONLY: &[&str] = &["browsing"];
/// Keys read from a game's settings only.
pub const GAME_ONLY: &[&str] = &["applicationId"];

/// The settings in effect for one game, and the game's own Discord application id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectiveSettings {
    pub settings: Settings,
    /// The game's own `applicationId` (17 to 20 digits); `None` uses the host's.
    pub application_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Layer {
    Config,
    Game,
}

/// The settings being built; `steamFields` and `steamKeys` are layered on their own and
/// combined at the end.
struct Wire {
    settings: Settings,
    steam_mode: SteamMode,
    steam_keys: Vec<String>,
}

impl Default for Wire {
    fn default() -> Self {
        let settings = Settings::default();
        let (steam_mode, steam_keys) = match &settings.steam_fields {
            SteamFields::None => (SteamMode::None, Vec::new()),
            SteamFields::StatusOnly => (SteamMode::Status, Vec::new()),
            SteamFields::Keys(keys) => (SteamMode::Keys, keys.clone()),
        };
        Wire {
            settings,
            steam_mode,
            steam_keys,
        }
    }
}

/// Overwrites `slot` when the value mapped.
fn put<T>(slot: &mut T, value: Option<T>) {
    if let Some(value) = value {
        *slot = value;
    }
}

impl Wire {
    fn apply(&mut self, layer: &Map<String, Value>, place: Layer) {
        for (key, value) in layer {
            self.set(key, value, place);
        }
    }

    fn set(&mut self, key: &str, v: &Value, place: Layer) {
        let s = &mut self.settings;
        match key {
            "enabled" => put(&mut s.enabled, values::flag(v)),
            "privacy" => put(&mut s.privacy, values::privacy(v)),
            "rules" => put(&mut s.rules, values::rules(v)),
            "hideAdult" => put(&mut s.hide_nsfw, values::flag(v)),
            "hideUnfocused" => put(&mut s.hide_when_unfocused, values::flag(v)),
            "idleHideMinutes" => put(
                &mut s.hide_after_idle_minutes,
                values::nullable_count(v, values::MAX_IDLE_MINUTES),
            ),
            "memberList" => put(&mut s.status_text_source, values::member_list(v)),
            "line1" => put(&mut s.line1, values::line(v)),
            "line2" => put(&mut s.line2, values::line(v)),
            "steamFields" => put(&mut self.steam_mode, values::steam_fields(v)),
            "steamKeys" => put(&mut self.steam_keys, values::steam_keys(v)),
            "unresolved" => put(&mut s.unresolved_token, values::unresolved(v)),
            "fallbackText" => put(&mut s.fallback_text, values::text(v, MAX_TEMPLATE)),
            "achievementFlashSeconds" => {
                put(
                    &mut s.achievement_flash_seconds,
                    values::nullable_count(v, values::MAX_FLASH_SECONDS),
                );
            }
            "party" => put(&mut s.show_party, values::flag(v)),
            "timer" => put(&mut s.timer, values::timer(v)),
            "largeImage" => put(&mut s.large_image, values::large_image(v)),
            "largeImageText" => put(&mut s.large_image_text, values::text(v, MAX_TEMPLATE)),
            "smallImage" => put(&mut s.small_image, values::small_image(v)),
            "smallImageText" => put(&mut s.small_image_text, values::text(v, MAX_TEMPLATE)),
            "clickable" => {
                if let Some(choice) = values::clickable(v) {
                    s.clickable_title = choice == Clickable::Title;
                    s.clickable_line2 = choice == Clickable::Line2;
                    s.clickable_art = choice == Clickable::Art;
                }
            }
            "buttons" => put(&mut s.buttons, values::buttons(v)),
            "name" => put(&mut s.name, values::name(v)),
            "browsing" if place == Layer::Config => put(&mut s.browsing_library, values::flag(v)),
            // `applicationId` is read by `parse_layers`; unknown keys are ignored.
            _ => {}
        }
    }

    fn into_settings(self) -> Settings {
        let mut settings = self.settings;
        settings.steam_fields = match self.steam_mode {
            SteamMode::None => SteamFields::None,
            SteamMode::Status => SteamFields::StatusOnly,
            SteamMode::Keys => SteamFields::Keys(self.steam_keys),
        };
        settings
    }
}

/// The settings in effect from the config layer (the defaults for all games) and one game's
/// layer, over [`Settings::default`] (equal to the `config.schema.json` defaults). Per key: a
/// game value that maps wins, else a config value that maps, else the default.
///
/// The game's `applicationId` is ignored when it equals the config's own `applicationId`: it
/// was inherited through core's merged game settings (the launcher stores `applicationId: ""`
/// with the defaults). The result always passes [`Settings::validate`].
pub fn parse_layers(config: &Map<String, Value>, game: &Map<String, Value>) -> EffectiveSettings {
    let mut wire = Wire::default();
    wire.apply(config, Layer::Config);
    wire.apply(game, Layer::Game);
    let application_id = game
        .get("applicationId")
        .filter(|id| config.get("applicationId") != Some(*id))
        .and_then(values::application_id);
    EffectiveSettings {
        settings: wire.into_settings(),
        application_id,
    }
}
