//! `IStoreBrowseService/GetItems`: assets, release, reviews and compatibility, keyless, for
//! many apps at once.

use serde::Deserialize;
use serde_json::json;

use super::{encode, nullable, API};
use crate::error::Error;
use crate::http::Client;

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct Item {
    /// Unlike `appid`, filled for unknown apps too.
    pub id: u32,
    /// 1 is found.
    pub success: i64,
    pub name: Option<String>,
    pub basic_info: Option<BasicInfo>,
    pub release: Option<Release>,
    pub assets: Option<Assets>,
    pub platforms: Option<Platforms>,
    pub reviews: Option<Reviews>,
}

impl Item {
    pub fn found(&self) -> bool {
        self.success == 1
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct BasicInfo {
    pub short_description: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct Release {
    pub steam_release_date: Option<i64>,
    pub original_release_date: Option<i64>,
    pub coming_soon: bool,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct Assets {
    /// Like `steam/apps/1/${FILENAME}?t=2`.
    pub asset_url_format: Option<String>,
    pub header: Option<String>,
    pub header_2x: Option<String>,
    pub library_capsule: Option<String>,
    pub library_capsule_2x: Option<String>,
    pub library_hero: Option<String>,
    pub library_hero_2x: Option<String>,
    /// A hash, not a file name.
    pub community_icon: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct Platforms {
    pub windows: bool,
    pub mac: bool,
    pub steamos_linux: bool,
    pub steam_deck_compat_category: u8,
    pub steam_os_compat_category: u8,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Reviews {
    pub summary_filtered: Option<Summary>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct Summary {
    pub review_count: u64,
    pub percent_positive: u8,
    pub review_score_label: Option<String>,
}

#[derive(Deserialize)]
struct Answer {
    response: Items,
}

#[derive(Deserialize)]
struct Items {
    #[serde(default, deserialize_with = "nullable")]
    store_items: Vec<Item>,
}

/// The items for the apps; unknown ones are among them, not found.
pub(crate) fn fetch(
    client: &Client<'_>,
    app_ids: &[u32],
    language: &str,
) -> Result<Vec<Item>, Error> {
    let ids: Vec<_> = app_ids.iter().map(|id| json!({"appid": id})).collect();
    let input = json!({
        "ids": ids,
        "context": {"language": language, "country_code": "US"},
        "data_request": {
            "include_assets": true,
            "include_release": true,
            "include_basic_info": true,
            "include_reviews": true,
            "include_platforms": true,
        },
    });
    let url = format!(
        "{API}/IStoreBrowseService/GetItems/v1/?input_json={}",
        encode(&input.to_string())
    );
    let answer: Answer = client.get_json(&url)?;
    Ok(answer.response.store_items)
}
