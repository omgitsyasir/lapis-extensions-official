//! The names of Steam's popular tags, keyless. Their ids are the same in every language.

use std::collections::HashMap;

use serde::Deserialize;

use super::STORE;
use crate::cache::{self, Cache};
use crate::error::Error;
use crate::http::Client;

#[derive(Debug, Deserialize)]
struct Tag {
    tagid: u32,
    name: String,
}

/// Tag id to name, in `language` (a Steam language name).
pub(crate) fn fetch(
    cache: &Cache<'_>,
    client: &Client<'_>,
    language: &str,
) -> Result<HashMap<u32, String>, Error> {
    let url = format!("{STORE}/tagdata/populartags/{language}");
    let tags: Vec<Tag> = cache.get_json(client, &url, cache::POPULAR_TAGS)?;
    Ok(tags.into_iter().map(|t| (t.tagid, t.name)).collect())
}
