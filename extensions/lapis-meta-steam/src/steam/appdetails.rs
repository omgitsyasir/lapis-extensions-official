//! The store's `appdetails`.

use std::collections::{BTreeMap, HashMap};

use serde::Deserialize;

use super::{encode, nullable, STORE};
use crate::error::Error;
use crate::http::Client;

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct AppData {
    #[serde(deserialize_with = "nullable")]
    pub short_description: String,
    #[serde(deserialize_with = "nullable")]
    pub about_the_game: String,
    #[serde(deserialize_with = "nullable")]
    pub developers: Vec<String>,
    #[serde(deserialize_with = "nullable")]
    pub publishers: Vec<String>,
    #[serde(deserialize_with = "nullable")]
    pub genres: Vec<Described>,
    #[serde(deserialize_with = "nullable")]
    pub categories: Vec<Category>,
    #[serde(deserialize_with = "nullable")]
    pub platforms: Platforms,
    pub website: Option<String>,
    pub controller_support: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub supported_languages: String,
    pub header_image: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub screenshots: Vec<Screenshot>,
    #[serde(deserialize_with = "nullable")]
    pub movies: Vec<Movie>,
    #[serde(deserialize_with = "nullable")]
    pub dlc: Vec<u32>,
    #[serde(deserialize_with = "nullable")]
    pub ratings: BTreeMap<String, Board>,
    pub metacritic: Option<Metacritic>,
    pub achievements: Option<Achievements>,
    pub release_date: Option<ReleaseDate>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Described {
    #[serde(default)]
    pub description: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Category {
    pub id: u32,
    #[serde(default)]
    pub description: String,
}

#[derive(Debug, Default, Clone, Copy, Deserialize)]
#[serde(default)]
pub(crate) struct Platforms {
    pub windows: bool,
    pub mac: bool,
    pub linux: bool,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Screenshot {
    #[serde(default)]
    pub path_thumbnail: String,
    pub path_full: String,
}

/// Every field is a raw value on purpose: Steam has changed this shape (old: `webm` and
/// `mp4` objects of `480` and `max` addresses; new: `hls_h264` and `dash_*` strings), and
/// a type nobody expected in one movie must not fail the whole page.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct Movie {
    pub name: serde_json::Value,
    pub thumbnail: serde_json::Value,
    pub webm: serde_json::Value,
    pub mp4: serde_json::Value,
    pub hls_h264: serde_json::Value,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Board {
    pub rating: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Metacritic {
    pub score: u32,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Achievements {
    #[serde(default)]
    pub total: u64,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ReleaseDate {
    #[serde(default)]
    pub coming_soon: bool,
}

#[derive(Deserialize)]
struct Entry {
    success: bool,
    /// Read only on success: without it Steam may put anything here.
    #[serde(default)]
    data: serde_json::Value,
}

/// The app's store page; `None` when the store has none.
pub(crate) fn fetch(
    client: &Client<'_>,
    app_id: u32,
    language: &str,
) -> Result<Option<AppData>, Error> {
    let url = format!(
        "{STORE}/api/appdetails?appids={app_id}&l={}&cc=us",
        encode(language)
    );
    let mut answer: HashMap<String, Entry> = client.get_json(&url)?;
    let unknown = || Error::BadResponse("Steam's answer was not understood");
    let entry = answer.remove(&app_id.to_string()).ok_or_else(unknown)?;
    if !entry.success {
        return Ok(None);
    }
    serde_json::from_value(entry.data)
        .map(Some)
        .map_err(|_| unknown())
}
