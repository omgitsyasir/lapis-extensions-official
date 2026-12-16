//! The `getGame` result, read tolerantly: missing arrays and objects are empty, mistyped
//! items are skipped, only a missing `title` makes the result unusable.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use super::{string, string_list, uint};
use crate::service::EngineError;

/// One entry of `links`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LinkDto {
    pub kind: String,
    pub label: Option<String>,
    pub url: String,
}

/// One artwork slot: the remote URL the metadata gave and the local file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImageDto {
    pub url: Option<String>,
    pub path: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ArtworkDto {
    pub cover: Option<ImageDto>,
    pub hero: Option<ImageDto>,
    pub icon: Option<ImageDto>,
    pub logo: Option<ImageDto>,
}

/// The stored playtime; it excludes the live run.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PlaytimeDto {
    pub total_seconds: u64,
    pub session_count: u64,
    pub last_played_at_ms: Option<u64>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AchievementsDto {
    pub unlocked: u32,
    pub total: u32,
}

/// The game record a service may read.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GameDto {
    pub game_id: String,
    pub title: String,
    pub tags: Vec<String>,
    pub collections: Vec<String>,
    pub links: Vec<LinkDto>,
    /// Provider namespace to id; numbers are kept as their decimal text.
    pub provider_ids: BTreeMap<String, String>,
    pub artwork: ArtworkDto,
    pub platform: Option<String>,
    pub playtime: PlaytimeDto,
    pub achievements: Option<AchievementsDto>,
    pub device_name: Option<String>,
    /// This extension's effective settings for the game (the stored keys).
    pub settings: Map<String, Value>,
}

fn object<'a>(obj: &'a Map<String, Value>, key: &str) -> Option<&'a Map<String, Value>> {
    obj.get(key).and_then(Value::as_object)
}

fn image(art: Option<&Map<String, Value>>, key: &str) -> Option<ImageDto> {
    let slot = object(art?, key)?;
    Some(ImageDto {
        url: string(slot, "url"),
        path: string(slot, "path"),
    })
}

fn links(value: Option<&Value>) -> Vec<LinkDto> {
    let items = value.and_then(Value::as_array);
    items
        .into_iter()
        .flatten()
        .filter_map(Value::as_object)
        .filter_map(|link| {
            Some(LinkDto {
                kind: string(link, "kind")?,
                label: string(link, "label"),
                url: string(link, "url")?,
            })
        })
        .collect()
}

fn provider_ids(value: Option<&Map<String, Value>>) -> BTreeMap<String, String> {
    value
        .into_iter()
        .flatten()
        .filter_map(|(k, v)| {
            let id = match v {
                Value::String(s) => s.clone(),
                Value::Number(n) => n.to_string(),
                _ => return None,
            };
            Some((k.clone(), id))
        })
        .collect()
}

fn achievements(value: Option<&Map<String, Value>>) -> Option<AchievementsDto> {
    let value = value?;
    let count = |key| uint(value, key).and_then(|n| u32::try_from(n).ok());
    Some(AchievementsDto {
        unlocked: count("unlocked")?,
        total: count("total")?,
    })
}

/// Parses a `getGame` result.
pub fn parse(result: &Value) -> Result<GameDto, EngineError> {
    let bad = || EngineError::Other("bad-result".to_owned());
    let obj = result.as_object().ok_or_else(bad)?;
    let title = string(obj, "title").ok_or_else(bad)?;
    let art = object(obj, "artwork");
    let playtime = object(obj, "playtime");
    Ok(GameDto {
        game_id: string(obj, "gameId").unwrap_or_default(),
        title,
        tags: string_list(obj.get("tags")),
        collections: string_list(obj.get("collections")),
        links: links(obj.get("links")),
        provider_ids: provider_ids(object(obj, "providerIds")),
        artwork: ArtworkDto {
            cover: image(art, "cover"),
            hero: image(art, "hero"),
            icon: image(art, "icon"),
            logo: image(art, "logo"),
        },
        platform: string(obj, "platform"),
        playtime: PlaytimeDto {
            total_seconds: playtime.and_then(|p| uint(p, "totalSeconds")).unwrap_or(0),
            session_count: playtime.and_then(|p| uint(p, "sessionCount")).unwrap_or(0),
            last_played_at_ms: playtime.and_then(|p| uint(p, "lastPlayedAtMs")),
        },
        achievements: achievements(object(obj, "achievements")),
        device_name: object(obj, "device").and_then(|d| string(d, "name")),
        settings: object(obj, "settings").cloned().unwrap_or_default(),
    })
}
