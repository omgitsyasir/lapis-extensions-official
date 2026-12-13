//! `search` and `discover`: the table of answers and the requests as lapis-core sends them.

use std::path::Path;

use lapis_domain::CanonicalId;
use lapis_extensions::{is_tag_id, SearchCandidate, TagGroup};
use lapis_meta_steam::http::Response;
use serde_json::{json, Value};

use super::{fixture, ok, FixtureTransport};

pub const STORESEARCH: &str = "https://store.steampowered.com/api/storesearch/?term=";
pub const POPULARTAGS: &str = "https://store.steampowered.com/tagdata/populartags/";
pub const QUERY: &str = "https://api.steampowered.com/IStoreQueryService/Query/v1/?input_json=";
const ITEMS: &str = "https://api.steampowered.com/IStoreBrowseService/GetItems/v1/?input_json=";

/// The tags whose own query a cold `discover` makes against the fixtures, because the groups'
/// queries show fewer than four games for them.
pub const TOP_UPS: [u32; 7] = [4004, 5716, 97376, 552282, 1664, 1625, 1716];

/// A file below `fixtures/steam/search/`.
pub fn found(name: &str) -> Vec<u8> {
    fixture(&format!("search/{name}"))
}

pub fn expected(name: &str) -> Value {
    serde_json::from_slice(&found(name)).unwrap()
}

fn tag_names(transport: &FixtureTransport) {
    transport.on(POPULARTAGS, "", vec![ok(found("populartags.json"))]);
}

/// Replaces the answers to the storesearch for `term` ("celeste" or "terraria").
pub fn on_storesearch(transport: &FixtureTransport, term: &str, answers: Vec<Response>) {
    transport.on(STORESEARCH, &format!("{term}&"), answers);
}

/// Replaces the answers to the `GetItems` call that holds `app` of the two searches.
pub fn on_items(transport: &FixtureTransport, app: u32, answers: Vec<Response>) {
    transport.on(ITEMS, &format!("%22appid%22%3A{app}%7D"), answers);
}

/// Storesearch, `GetItems` and the tag names, for "celeste" and "terraria".
pub fn search_transport() -> FixtureTransport {
    let transport = FixtureTransport::default();
    for (term, app) in [("celeste", 504230), ("terraria", 105600)] {
        let search = ok(found(&format!("storesearch_{term}.json")));
        on_storesearch(&transport, term, vec![search]);
        let items = ok(found(&format!("getitems_{term}.json")));
        on_items(&transport, app, vec![items]);
    }
    tag_names(&transport);
    transport
}

fn tagids(ids: &str) -> String {
    format!("%22tagids%22%3A%5B{ids}")
}

/// Only the tag names; a test adds the queries.
pub fn names_transport() -> FixtureTransport {
    let transport = FixtureTransport::default();
    tag_names(&transport);
    transport
}

/// The tag names and every query the cold `tags` makes.
pub fn discover_transport() -> FixtureTransport {
    let transport = FixtureTransport::default();
    tag_names(&transport);
    let groups = [("themes_moods", "4166%2C"), ("genres", "19%2C")];
    for (file, first) in groups {
        let answer = ok(found(&format!("query_{file}.json")));
        transport.on(QUERY, &tagids(first), vec![answer]);
    }
    for tag in TOP_UPS {
        let answer = ok(found(&format!("query_tag_{tag}.json")));
        transport.on(QUERY, &tagids(&format!("{tag}%5D")), vec![answer]);
    }
    transport
}

/// The tag names and the platformers' query.
pub fn by_tag_transport() -> FixtureTransport {
    let transport = FixtureTransport::default();
    tag_names(&transport);
    let answer = ok(found("query_bytag_1625.json"));
    transport.on(QUERY, &tagids("1625%5D"), vec![answer]);
    transport
}

fn line(method: &str, params: Value) -> String {
    let request = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    format!("{request}\n")
}

pub fn search_params(query: &str, limit: u32, dir: &Path) -> Value {
    json!({
        "protocolVersion": 1,
        "capability": "metadata:steam",
        "query": query,
        "limit": limit,
        "language": "en",
        "dataDir": dir,
    })
}

pub fn search_request(query: &str, limit: u32, dir: &Path) -> String {
    line("search", search_params(query, limit, dir))
}

pub fn tags_request(dir: &Path) -> String {
    let params = json!({
        "protocolVersion": 1,
        "capability": "metadata:steam",
        "mode": "tags",
        "language": "en",
        "dataDir": dir,
    });
    line("discover", params)
}

pub fn by_tag_request(tag_id: &str, limit: u32, dir: &Path) -> String {
    let params = json!({
        "protocolVersion": 1,
        "capability": "metadata:steam",
        "mode": "byTag",
        "tagId": tag_id,
        "limit": limit,
        "language": "en",
        "dataDir": dir,
    });
    line("discover", params)
}

fn assert_address(url: &str) {
    assert!(
        url.starts_with("https://") || url.starts_with("http://"),
        "{url}"
    );
    assert!(
        url.len() <= 2048 && !url.chars().any(char::is_control),
        "{url}"
    );
}

/// Reads each candidate of `result` as the host does and writes it again.
pub fn assert_candidates(result: &Value) -> usize {
    let sent = result["candidates"].as_array().unwrap();
    assert!(!sent.is_empty());
    for candidate in sent {
        let read: SearchCandidate = serde_json::from_value(candidate.clone()).unwrap();
        // Nothing the host does not know is sent.
        let again = serde_json::to_value(&read).unwrap();
        let read_again: SearchCandidate = serde_json::from_value(again.clone()).unwrap();
        assert_eq!(read, read_again);
        for member in candidate.as_object().unwrap().keys() {
            assert!(again.get(member).is_some(), "{member} was dropped");
        }
        let id: CanonicalId = read.canonical_id.clone();
        assert_eq!(id.namespace(), "steam");
        assert!(!id.key().is_empty() && id.key().bytes().all(|b| b.is_ascii_digit()));
        assert!(!read.title.trim().is_empty() && read.title.chars().count() <= 256);
        assert_eq!(read.title, read.title.trim());
        assert!(read.tags.len() <= 32);
        for tag in &read.tags {
            assert!(!tag.trim().is_empty() && tag.chars().count() <= 64, "{tag}");
        }
        assert!(read.release_year.is_none_or(|y| (1900..=2200).contains(&y)));
        assert!(read
            .short_description
            .as_ref()
            .is_none_or(|d| d.chars().count() <= 1024));
        let art = &read.artwork;
        for url in [
            &art.capsule_url,
            &art.cover_url,
            &art.header_url,
            &art.hero_url,
        ] {
            url.iter().for_each(|u| assert_address(u));
        }
    }
    let mut ids: Vec<_> = sent.iter().map(|c| &c["canonicalId"]).collect();
    ids.dedup();
    assert_eq!(ids.len(), sent.len());
    sent.len()
}

/// Reads each group of a `tags` result as the host does, and applies the host's rules.
pub fn assert_groups(result: &Value) -> usize {
    let groups = result["groups"].as_array().unwrap();
    assert!(!groups.is_empty() && groups.len() <= 64);
    let mut count = 0;
    for group in groups {
        let read: TagGroup = serde_json::from_value(group.clone()).unwrap();
        let again: TagGroup = serde_json::from_value(serde_json::to_value(&read).unwrap()).unwrap();
        assert_eq!(read, again);
        assert!(is_tag_id(&read.id) && !read.title.trim().is_empty());
        assert_eq!(
            read.title.chars().count(),
            read.title.trim().chars().count()
        );
        assert_eq!(
            group["kind"].as_str(),
            serde_json::to_value(read.kind).unwrap().as_str()
        );
        assert_ne!(group["kind"], "other");
        assert!(!read.tags.is_empty());
        for tag in &read.tags {
            count += 1;
            assert!(is_tag_id(&tag.id), "{}", tag.id);
            assert!(!tag.name.trim().is_empty() && tag.name.chars().count() <= 128);
            assert!(tag.art_urls.len() <= 4);
            tag.art_urls.iter().for_each(|u| assert_address(u));
        }
    }
    assert!(count <= 500);
    count
}
