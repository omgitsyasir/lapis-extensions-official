//! From the engine's values to the presence inputs: game facts, localization, run attributes
//! and rich presence.

use std::collections::BTreeMap;

use crate::contract::game::{GameDto, ImageDto};
use crate::contract::presence_text::{PresenceTextDto, STEAM_FORMAT};
use crate::presence::{Achievements, Art, GameFacts, Links, Localization, RunAttributes};

/// The provider namespace whose id is a Steam app id.
pub const STEAM_NAMESPACE: &str = "steam";
/// The run attribute that makes a run private when it is exactly `"true"`.
pub const PRIVATE_ATTRIBUTE: &str = "private";
/// The rich-presence key the `status` member of `richPresence` is stored under.
pub const STATUS_FIELD: &str = "status";

/// The remote URL of an artwork slot: `https://` only; the local `path` is never used
/// (Discord cannot show local files).
fn remote_url(image: &Option<ImageDto>) -> Option<String> {
    image
        .as_ref()?
        .url
        .as_ref()
        .filter(|url| url.starts_with("https://"))
        .cloned()
}

fn first_link(dto: &GameDto, kind: &str) -> Option<String> {
    dto.links
        .iter()
        .find(|link| link.kind == kind)
        .map(|link| link.url.clone())
}

/// A Steam app id: all digits and fits a `u32`.
fn steam_app_id(dto: &GameDto) -> Option<u32> {
    let id = dto.provider_ids.get(STEAM_NAMESPACE)?;
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    id.parse().ok()
}

/// The game facts of a `getGame` result. `total_playtime_seconds` is the stored total; the
/// live run is added at render time ([`live_playtime`]).
pub fn facts_from(dto: &GameDto) -> GameFacts {
    GameFacts {
        title: dto.title.clone(),
        tags: dto.tags.clone(),
        collections: dto.collections.clone(),
        art: Art {
            cover: remote_url(&dto.artwork.cover),
            hero: remote_url(&dto.artwork.hero),
            icon: remote_url(&dto.artwork.icon),
            logo: remote_url(&dto.artwork.logo),
        },
        links: Links {
            store: first_link(dto, "store"),
            website: first_link(dto, "website"),
            pcgamingwiki: None,
        },
        steam_app_id: steam_app_id(dto),
        platform: dto.platform.clone(),
        total_playtime_seconds: dto.playtime.total_seconds,
        achievements: dto.achievements.map(|a| Achievements {
            unlocked: a.unlocked,
            total: a.total,
        }),
    }
}

/// The localization of a `getPresenceText` result: Steam tables only (the requested language
/// and the fallback); `null` and other formats give none.
pub fn localization_from(dto: Option<&PresenceTextDto>) -> Option<Localization> {
    let dto = dto.filter(|d| d.format == STEAM_FORMAT)?;
    let fallback = dto.fallback.as_ref().map(|f| f.tokens.clone());
    Some(Localization::new(
        dto.tokens.clone(),
        fallback.unwrap_or_default(),
    ))
}

/// The run attributes the presence reads: `private` exactly `"true"` plays privately.
pub fn attributes_from(attributes: &BTreeMap<String, String>) -> RunAttributes {
    RunAttributes {
        play_privately: attributes.get(PRIVATE_ATTRIBUTE).map(String::as_str) == Some("true"),
        hud_hidden: false,
    }
}

/// The rich-presence map: the fields, plus `status` when given and the fields have none.
pub fn rich_presence_from(
    fields: &BTreeMap<String, String>,
    status: Option<&str>,
) -> BTreeMap<String, String> {
    let mut map = fields.clone();
    if let Some(status) = status {
        map.entry(STATUS_FIELD.to_owned())
            .or_insert_with(|| status.to_owned());
    }
    map
}

/// The stored total plus the live run so far, in seconds.
pub fn live_playtime(stored_seconds: u64, started_at_ms: u64, now_ms: u64) -> u64 {
    stored_seconds.saturating_add(now_ms.saturating_sub(started_at_ms) / 1000)
}
