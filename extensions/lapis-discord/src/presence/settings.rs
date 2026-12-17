//! The Discord settings model: [`Settings`] are the defaults for all games (every P8 option with
//! its ROADMAP default); [`GameOverrides`] hold the same fields per game, each optional
//! (absent means "Use default"). Unknown JSON fields are ignored for forward compatibility.
//!
//! This is the internal model. The stored format (the extension config and the per-game
//! settings) is the launcher's `DiscordSettings` key set, read by
//! [`settings_wire`](super::settings_wire); the serde names here are not the stored format.

use serde::{Deserialize, Serialize};

use super::settings_merge;

/// How much a presence shows, from most to least: `Full < GameOnly < Generic < Off`.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "camelCase")]
pub enum Privacy {
    #[default]
    Full,
    GameOnly,
    Generic,
    Off,
}

/// What a rule matches: a tag (case-insensitive) or a collection (exact).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RuleMatch {
    Tag(String),
    Collection(String),
}

/// A privacy rule: games matching it get at least this privacy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    #[serde(rename = "match")]
    pub matcher: RuleMatch,
    pub privacy: Privacy,
}

/// Which text Discord shows in the member list ("Playing ...").
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StatusTextSource {
    #[default]
    GameTitle,
    Line1,
    Line2,
    AppName,
}

/// Which Steam rich-presence keys `{field:<key>}` may show.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SteamFields {
    None,
    #[default]
    StatusOnly,
    Keys(Vec<String>),
}

/// What a `#token` without a localization shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UnresolvedToken {
    Hide,
    #[default]
    Fallback,
    Raw,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Timer {
    #[default]
    SessionElapsed,
    None,
    TotalPlaytime,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LargeImage {
    #[default]
    Cover,
    Hero,
    Icon,
    Logo,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SmallImage {
    #[default]
    LapisLogo,
    PlatformIcon,
    Device,
    None,
}

/// One button under the card.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ButtonKind {
    StorePage,
    Website,
    PcGamingWiki,
    Custom { label: String, url: String },
}

/// Whether the activity name carries the game title or stays the Discord app's name.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NameChoice {
    #[default]
    GameIfPossible,
    Lapis,
}

/// The defaults for all games (internal model; the stored keys are read by
/// [`parse_layers`](super::settings_wire::parse_layers)). `Default` gives the ROADMAP defaults,
/// equal to the `config.schema.json` defaults.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub enabled: bool,
    pub privacy: Privacy,
    pub rules: Vec<Rule>,
    pub hide_nsfw: bool,
    pub hide_when_unfocused: bool,
    pub hide_after_idle_minutes: Option<u32>,
    pub status_text_source: StatusTextSource,
    pub line1: String,
    pub line2: String,
    pub steam_fields: SteamFields,
    pub unresolved_token: UnresolvedToken,
    pub fallback_text: String,
    pub achievement_flash_seconds: Option<u32>,
    pub show_party: bool,
    pub timer: Timer,
    pub large_image: LargeImage,
    pub small_image: SmallImage,
    pub large_image_text: String,
    pub small_image_text: String,
    pub clickable_title: bool,
    pub clickable_line2: bool,
    pub clickable_art: bool,
    pub buttons: Vec<ButtonKind>,
    pub name: NameChoice,
    pub browsing_library: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            enabled: true,
            privacy: Privacy::Full,
            rules: Vec::new(),
            hide_nsfw: false,
            hide_when_unfocused: false,
            hide_after_idle_minutes: None,
            status_text_source: StatusTextSource::GameTitle,
            line1: "{status}".to_owned(),
            line2: String::new(),
            steam_fields: SteamFields::StatusOnly,
            unresolved_token: UnresolvedToken::Fallback,
            fallback_text: "In game".to_owned(),
            achievement_flash_seconds: None,
            show_party: true,
            timer: Timer::SessionElapsed,
            large_image: LargeImage::Cover,
            small_image: SmallImage::LapisLogo,
            large_image_text: "{title}".to_owned(),
            small_image_text: "Lapis".to_owned(),
            clickable_title: false,
            clickable_line2: false,
            clickable_art: false,
            buttons: vec![ButtonKind::StorePage],
            name: NameChoice::GameIfPossible,
            browsing_library: false,
        }
    }
}

/// Per-game overrides (internal model): every field of [`Settings`] except
/// `browsing_library` (defaults only), each optional (absent or `null` means "Use default"),
/// plus the per-game Discord application id. `GameOverrides::default()` is "Reset to default"
/// for every field.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GameOverrides {
    pub enabled: Option<bool>,
    pub privacy: Option<Privacy>,
    pub rules: Option<Vec<Rule>>,
    pub hide_nsfw: Option<bool>,
    pub hide_when_unfocused: Option<bool>,
    /// Absent: use the default; `null`: off; a number: that value.
    #[serde(
        deserialize_with = "settings_merge::nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub hide_after_idle_minutes: Option<Option<u32>>,
    pub status_text_source: Option<StatusTextSource>,
    pub line1: Option<String>,
    pub line2: Option<String>,
    pub steam_fields: Option<SteamFields>,
    pub unresolved_token: Option<UnresolvedToken>,
    pub fallback_text: Option<String>,
    /// Absent: use the default; `null`: off; a number: that value.
    #[serde(
        deserialize_with = "settings_merge::nullable",
        skip_serializing_if = "Option::is_none"
    )]
    pub achievement_flash_seconds: Option<Option<u32>>,
    pub show_party: Option<bool>,
    pub timer: Option<Timer>,
    pub large_image: Option<LargeImage>,
    pub small_image: Option<SmallImage>,
    pub large_image_text: Option<String>,
    pub small_image_text: Option<String>,
    pub clickable_title: Option<bool>,
    pub clickable_line2: Option<bool>,
    pub clickable_art: Option<bool>,
    pub buttons: Option<Vec<ButtonKind>>,
    pub name: Option<NameChoice>,
    /// Per game only: a Discord application id (17 to 20 digits) used instead of the host's.
    pub application_id: Option<String>,
}
