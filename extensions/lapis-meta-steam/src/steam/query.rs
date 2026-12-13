//! `IStoreQueryService/Query`: games that carry any of some tags, keyless.

use serde::Deserialize;
use serde_json::json;

use super::store_items::{Item, TAGS};
use super::{encode, nullable, API};
use crate::cache::{self, Cache};
use crate::error::Error;
use crate::http::Client;

/// Steam's order of games by how much they sell now, for the top of a tag. The default order
/// is by app id, which shows the oldest games first.
const SORT_BY_POPULARITY: u32 = 13;

#[derive(Debug, Default)]
pub(crate) struct Games {
    /// All the games that match, not only those returned.
    pub total: Option<u64>,
    pub items: Vec<Item>,
}

#[derive(Deserialize)]
struct Answer {
    response: Response,
}

#[derive(Deserialize)]
struct Response {
    #[serde(default)]
    metadata: Metadata,
    #[serde(default, deserialize_with = "nullable")]
    store_items: Vec<Item>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Metadata {
    total_matching_records: Option<u64>,
}

/// The first `count` games that carry any of `tag_ids`, with their art and tags.
pub(crate) fn fetch(
    cache: &Cache<'_>,
    client: &Client<'_>,
    tag_ids: &[u32],
    count: usize,
    language: &str,
) -> Result<Games, Error> {
    let input = json!({
        "query": {
            "start": 0,
            "count": count,
            "sort": SORT_BY_POPULARITY,
            "filters": {
                "type_filters": {"include_games": true},
                "tagids_must_match": [{"tagids": tag_ids}],
            },
        },
        "context": {"language": language, "country_code": "US"},
        "data_request": {
            "include_assets": true,
            "include_release": true,
            "include_basic_info": true,
            "include_tag_count": TAGS,
        },
    });
    let url = format!(
        "{API}/IStoreQueryService/Query/v1/?input_json={}",
        encode(&input.to_string())
    );
    let answer: Answer = cache.get_json(client, &url, cache::TAG_LISTS)?;
    Ok(Games {
        total: answer.response.metadata.total_matching_records,
        items: answer.response.store_items,
    })
}
