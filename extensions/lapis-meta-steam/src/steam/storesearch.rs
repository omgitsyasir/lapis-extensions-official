//! The store's search box, keyless: the games whose names match a text.

use serde::Deserialize;

use super::{encode, nullable, STORE};
use crate::cache::{self, Cache};
use crate::error::Error;
use crate::http::Client;

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Answer {
    #[serde(deserialize_with = "nullable")]
    items: Vec<Hit>,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct Hit {
    #[serde(rename = "type")]
    pub kind: String,
    pub name: String,
    pub id: u32,
    pub tiny_image: Option<String>,
}

/// The apps that match, best first. Other items (bundles, packages) are left out.
pub(crate) fn fetch(
    cache: &Cache<'_>,
    client: &Client<'_>,
    query: &str,
    language: &str,
) -> Result<Vec<Hit>, Error> {
    let url = format!(
        "{STORE}/api/storesearch/?term={}&l={language}&cc=US",
        encode(query)
    );
    let answer: Answer = cache.get_json(client, &url, cache::SEARCH)?;
    Ok(answer
        .items
        .into_iter()
        .filter(|h| h.kind == "app")
        .collect())
}
