//! The keyed fallback: `GetSchemaForGame`, with rarity from the keyless percentages. The
//! shape is Valve's documented one; it has not been checked against the live API.

use std::collections::HashMap;

use serde::Deserialize;
use serde_json::Value;

use super::achievements::{IconSource, Raw};
use super::{encode, nullable, API};
use crate::config::ApiKey;
use crate::error::Error;
use crate::http::{json, Client};

#[derive(Deserialize)]
struct Answer {
    game: Game,
}

#[derive(Deserialize)]
struct Game {
    #[serde(default, rename = "availableGameStats")]
    stats: Option<Stats>,
}

#[derive(Deserialize)]
struct Stats {
    #[serde(default, deserialize_with = "nullable")]
    achievements: Vec<Entry>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Entry {
    name: String,
    #[serde(rename = "displayName")]
    display_name: Option<String>,
    description: Option<String>,
    hidden: u8,
    icon: Option<String>,
    icongray: Option<String>,
}

/// The game's achievements, or `None` when Steam refuses the key.
pub(crate) fn fetch(
    client: &Client<'_>,
    app_id: u32,
    language: &str,
    key: &ApiKey,
) -> Result<Option<Vec<Raw>>, Error> {
    let url = format!(
        "{API}/ISteamUserStats/GetSchemaForGame/v2/?appid={app_id}&l={}&key={}",
        encode(language),
        key.reveal()
    );
    let response = client.get_keyed(&url)?;
    if matches!(response.status, 401 | 403) {
        eprintln!("warning: Steam refused the Web API key in config.json");
        return Ok(None);
    }
    let answer: Answer = json(&response)?;
    let entries = answer
        .game
        .stats
        .map(|s| s.achievements)
        .unwrap_or_default();
    if entries.is_empty() {
        return Ok(Some(Vec::new()));
    }
    let mut percents = percentages(client, app_id);
    let raw = |entry: Entry| Raw {
        percent: percents.remove(&entry.name),
        api_name: entry.name,
        name: entry.display_name.unwrap_or_default(),
        description: entry.description.unwrap_or_default(),
        hidden: entry.hidden != 0,
        icon: entry.icon.map(IconSource::Url),
        icon_locked: entry.icongray.map(IconSource::Url),
    };
    Ok(Some(entries.into_iter().map(raw).collect()))
}

#[derive(Deserialize)]
struct Percentages {
    achievementpercentages: PercentList,
}

#[derive(Deserialize)]
struct PercentList {
    #[serde(default, deserialize_with = "nullable")]
    achievements: Vec<Percent>,
}

#[derive(Deserialize)]
struct Percent {
    name: String,
    /// A string, but a number is accepted too.
    percent: Value,
}

/// Rarity is an extra: any failure leaves it out.
fn percentages(client: &Client<'_>, app_id: u32) -> HashMap<String, String> {
    let url =
        format!("{API}/ISteamUserStats/GetGlobalAchievementPercentagesForApp/v2/?gameid={app_id}");
    let Ok(answer) = client.get_json::<Percentages>(&url) else {
        return HashMap::new();
    };
    let text = |percent: Value| match percent {
        Value::String(text) => text,
        other => other.to_string(),
    };
    let entries = answer.achievementpercentages.achievements.into_iter();
    entries.map(|p| (p.name, text(p.percent))).collect()
}
