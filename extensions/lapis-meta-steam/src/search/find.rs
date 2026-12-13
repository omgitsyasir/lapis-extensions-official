//! `search`: the games whose names match a text.

use std::collections::HashSet;

use super::candidate;
use super::{left_out, SearchResult};
use crate::cache::Cache;
use crate::error::Error;
use crate::http::Client;
use crate::steam::{populartags, store_items, storesearch};

/// One storesearch, then, when it found anything, the tag names and one `GetItems` for the
/// games found. Those two only add to a candidate: without them it still has its title and
/// capsule.
pub(crate) fn search(
    cache: &Cache<'_>,
    client: &Client<'_>,
    query: &str,
    limit: usize,
    language: &str,
) -> Result<SearchResult, Error> {
    let mut seen = HashSet::new();
    let mut hits = storesearch::fetch(cache, client, query, language)?;
    hits.retain(|hit| seen.insert(hit.id));
    hits.truncate(limit);
    if hits.is_empty() {
        return Ok(SearchResult { candidates: vec![] });
    }
    let names = populartags::fetch(cache, client, language)
        .inspect_err(left_out)
        .unwrap_or_default();
    let ids: Vec<u32> = hits.iter().map(|hit| hit.id).collect();
    let items = store_items::fetch_tagged(cache, client, &ids, language)
        .inspect_err(left_out)
        .unwrap_or_default();
    let candidates = hits.iter().filter_map(|hit| {
        let item = items.iter().find(|i| i.id == hit.id && i.found());
        candidate::build(hit.id, item, Some(hit), &names)
    });
    Ok(SearchResult {
        candidates: candidates.collect(),
    })
}
