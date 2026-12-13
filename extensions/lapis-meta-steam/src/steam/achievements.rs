//! `IPlayerService/GetGameAchievements`, keyless.

use serde::Deserialize;

use super::{encode, nullable, API};
use crate::error::Error;
use crate::http::Client;

/// One achievement from either source.
#[derive(Debug)]
pub(crate) struct Raw {
    pub api_name: String,
    pub name: String,
    pub description: String,
    pub hidden: bool,
    /// As Steam wrote it.
    pub percent: Option<String>,
    pub icon: Option<IconSource>,
    pub icon_locked: Option<IconSource>,
}

#[derive(Debug)]
pub(crate) enum IconSource {
    /// A file in the app's community images.
    File(String),
    Url(String),
}

#[derive(Deserialize)]
struct Answer {
    response: List,
}

#[derive(Deserialize)]
struct List {
    #[serde(default, deserialize_with = "nullable")]
    achievements: Vec<Entry>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Entry {
    #[serde(deserialize_with = "nullable")]
    internal_name: String,
    localized_name: Option<String>,
    localized_desc: Option<String>,
    icon: Option<String>,
    icon_gray: Option<String>,
    hidden: bool,
    player_percent_unlocked: Option<String>,
}

/// In Steam's order; empty for a game without achievements.
pub(crate) fn fetch(client: &Client<'_>, app_id: u32, language: &str) -> Result<Vec<Raw>, Error> {
    let url = format!(
        "{API}/IPlayerService/GetGameAchievements/v1/?appid={app_id}&language={}",
        encode(language)
    );
    let answer: Answer = client.get_json(&url)?;
    let raw = |entry: Entry| Raw {
        api_name: entry.internal_name,
        name: entry.localized_name.unwrap_or_default(),
        description: entry.localized_desc.unwrap_or_default(),
        hidden: entry.hidden,
        percent: entry.player_percent_unlocked,
        icon: entry.icon.map(IconSource::File),
        icon_locked: entry.icon_gray.map(IconSource::File),
    };
    Ok(answer.response.achievements.into_iter().map(raw).collect())
}
