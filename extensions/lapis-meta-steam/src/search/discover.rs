//! `discover`: Steam's tags, with a few games' art each, and the games of one tag.

use super::candidate::{self, art_url};
use super::curated::{self, GROUPS};
use super::{left_out, Group, SearchResult, Tag, TagsResult, MAX_ART, MAX_NAME_CHARS};
use crate::cache::Cache;
use crate::error::Error;
use crate::http::Client;
use crate::map::given;
use crate::steam::query::{self, Games};
use crate::steam::{populartags, store_items::Item};

/// How many games one group's query asks for.
const GROUP_GAMES: usize = 100;
/// How many games a tag's own query asks for, when the group's did not show enough.
const TAG_GAMES: usize = 8;
/// For how many tags of a group such a query is made, at most.
const TOP_UPS: usize = 6;

/// Every curated tag Steam names, in groups. A cold call asks for the tag names, one query
/// for each group and a query for each of at most [`TOP_UPS`] tags per group that the group's
/// query left short of art. A query that fails only shortens the art.
pub(crate) fn tags(
    cache: &Cache<'_>,
    client: &Client<'_>,
    language: &str,
) -> Result<TagsResult, Error> {
    let names = populartags::fetch(cache, client, language)?;
    let mut groups = Vec::new();
    for curated in &GROUPS {
        let named = |id: &u32| names.get(id).is_some_and(|n| !n.trim().is_empty());
        let ids: Vec<u32> = curated.tag_ids.iter().copied().filter(named).collect();
        if ids.is_empty() {
            continue;
        }
        let games = query::fetch(cache, client, &ids, GROUP_GAMES, language)
            .inspect_err(left_out)
            .unwrap_or_default();
        let mut tags: Vec<Tag> = ids.iter().map(|&id| tag(id, &names[&id], &games)).collect();
        let short = tags.iter_mut().filter(|t| t.art_urls.len() < MAX_ART);
        for tag in short.take(TOP_UPS) {
            top_up(cache, client, tag, language);
        }
        groups.push(group(curated, tags));
    }
    Ok(TagsResult { groups })
}

fn group(curated: &curated::Group, tags: Vec<Tag>) -> Group {
    Group {
        id: curated.id,
        title: curated.title,
        kind: curated.kind,
        tags,
    }
}

/// A tag with the art of the first games of `games` that carry it.
fn tag(id: u32, name: &str, games: &Games) -> Tag {
    let carrying = games
        .items
        .iter()
        .filter(|item| item.found() && item.tags.iter().any(|t| t.tagid == id));
    Tag {
        id: id.to_string(),
        name: name_of(name),
        game_count: None,
        art_urls: art_of(carrying),
    }
}

fn name_of(name: &str) -> String {
    given(name)
        .unwrap_or_default()
        .chars()
        .take(MAX_NAME_CHARS)
        .collect()
}

/// At most [`MAX_ART`] different addresses, in the order of the games.
fn art_of<'a>(items: impl Iterator<Item = &'a Item>) -> Vec<String> {
    let mut urls: Vec<String> = Vec::new();
    for url in items.filter_map(art_url) {
        if urls.len() < MAX_ART && !urls.contains(&url) {
            urls.push(url);
        }
    }
    urls
}

/// Asks for the tag's own games: they fill up its art, and their number is its game count.
fn top_up(cache: &Cache<'_>, client: &Client<'_>, tag: &mut Tag, language: &str) {
    let Ok(id) = tag.id.parse::<u32>() else {
        return;
    };
    let games = query::fetch(cache, client, &[id], TAG_GAMES, language);
    let games = match games {
        Ok(games) => games,
        Err(error) => return left_out(&error),
    };
    let have = std::mem::take(&mut tag.art_urls);
    let more = games.items.iter().filter(|item| item.found());
    let extra = art_of(more);
    tag.art_urls = have;
    for url in extra {
        if tag.art_urls.len() < MAX_ART && !tag.art_urls.contains(&url) {
            tag.art_urls.push(url);
        }
    }
    tag.game_count = games.total;
}

/// The first `limit` games that carry `tag_id`.
pub(crate) fn by_tag(
    cache: &Cache<'_>,
    client: &Client<'_>,
    tag_id: u32,
    limit: usize,
    language: &str,
) -> Result<SearchResult, Error> {
    let games = query::fetch(cache, client, &[tag_id], limit, language)?;
    let names = populartags::fetch(cache, client, language)
        .inspect_err(left_out)
        .unwrap_or_default();
    let mut seen = std::collections::HashSet::new();
    let found = games
        .items
        .iter()
        .filter(|i| i.found() && seen.insert(i.id));
    let candidates = found
        .filter_map(|item| candidate::build(item.id, Some(item), None, &names))
        .take(limit);
    Ok(SearchResult {
        candidates: candidates.collect(),
    })
}
