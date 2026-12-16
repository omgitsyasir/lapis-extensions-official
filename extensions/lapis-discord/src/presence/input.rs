//! The inputs the wire layer will fill from core (no wire types yet): the game's record
//! fields, the state of the current run, and Steam localization text.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Remote artwork URLs (never local paths: Discord cannot show local files).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Art {
    pub cover: Option<String>,
    pub hero: Option<String>,
    pub icon: Option<String>,
    pub logo: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Links {
    pub store: Option<String>,
    pub website: Option<String>,
    pub pcgamingwiki: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Achievements {
    pub unlocked: u32,
    pub total: u32,
}

/// The game's record fields the presence may use.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GameFacts {
    pub title: String,
    pub tags: Vec<String>,
    pub collections: Vec<String>,
    pub art: Art,
    pub links: Links,
    pub steam_app_id: Option<u32>,
    pub platform: Option<String>,
    pub total_playtime_seconds: u64,
    pub achievements: Option<Achievements>,
}

/// Run attributes set at launch or during the run (by the host or the HUD).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RunAttributes {
    pub play_privately: bool,
    pub hud_hidden: bool,
}

/// The party size reported for the run; either part may be unknown.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RunParty {
    pub size: Option<u32>,
    pub max: Option<u32>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LastAchievement {
    pub name: String,
    pub unlocked_at_unix_ms: u64,
}

/// The current run on this device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RunState {
    pub started_at_unix_ms: u64,
    pub device: Option<String>,
    /// Steam rich-presence keys and values, as the game set them.
    pub rich_presence: BTreeMap<String, String>,
    pub party: Option<RunParty>,
    pub attributes: RunAttributes,
    pub focused: bool,
    pub idle_seconds: u64,
    pub last_achievement: Option<LastAchievement>,
}

impl Default for RunState {
    fn default() -> Self {
        RunState {
            started_at_unix_ms: 0,
            device: None,
            rich_presence: BTreeMap::new(),
            party: None,
            attributes: RunAttributes::default(),
            focused: true,
            idle_seconds: 0,
            last_achievement: None,
        }
    }
}

/// Steam rich-presence localization: the user's language and English, each token (without
/// `#`) to text. Lookups ignore case and try the user's language first, then English.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Localization {
    pub language: BTreeMap<String, String>,
    pub english: BTreeMap<String, String>,
}

impl Localization {
    /// Builds the tables; keys are stored lowercase without a leading `#`.
    pub fn new<K: AsRef<str>, V: Into<String>>(
        language: impl IntoIterator<Item = (K, V)>,
        english: impl IntoIterator<Item = (K, V)>,
    ) -> Self {
        Localization {
            language: table(language),
            english: table(english),
        }
    }

    /// The text of `token` (with or without `#`, any case): the user's language, then English.
    pub fn get(&self, token: &str) -> Option<&str> {
        let key = normalize(token);
        lookup(&self.language, &key).or_else(|| lookup(&self.english, &key))
    }
}

fn table<K: AsRef<str>, V: Into<String>>(
    entries: impl IntoIterator<Item = (K, V)>,
) -> BTreeMap<String, String> {
    entries
        .into_iter()
        .map(|(k, v)| (normalize(k.as_ref()), v.into()))
        .collect()
}

fn lookup<'a>(map: &'a BTreeMap<String, String>, key: &str) -> Option<&'a str> {
    if let Some(text) = map.get(key) {
        return Some(text);
    }
    // Tables deserialized from JSON may keep their original case.
    map.iter()
        .find(|(k, _)| normalize(k) == key)
        .map(|(_, v)| v.as_str())
}

fn normalize(token: &str) -> String {
    token.trim().trim_start_matches('#').to_lowercase()
}
