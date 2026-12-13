//! Keyless smoke tests of `search` and `discover` against the real Steam:
//! `cargo test -- --ignored live_search`. They need the internet.

mod support;

use std::time::Duration;

use lapis_meta_steam::http::SystemClock;
use lapis_meta_steam::http_ureq::UreqTransport;
use lapis_meta_steam::serve;
use serde_json::Value;
use support::search::{
    assert_candidates, assert_groups, by_tag_request, search_request, tags_request,
};
use support::{result, DataDir};

/// The `result` of one request with the real network.
fn ask(line: &str) -> Value {
    let mut written = Vec::new();
    serve(
        line.as_bytes(),
        &mut written,
        &SystemClock,
        &UreqTransport::new(),
    )
    .unwrap();
    let text = String::from_utf8(written).unwrap();
    result(serde_json::from_str(&text).unwrap())
}

fn pause() {
    // Be polite between tests.
    std::thread::sleep(Duration::from_millis(500));
}

#[test]
#[ignore = "needs the internet"]
fn live_search_finds_terraria() {
    let dir = DataDir::new("live-search");
    let line = search_request("terraria", 10, &dir.0);
    let found = ask(&line);
    assert_candidates(&found);
    let candidates = found["candidates"].as_array().unwrap();
    let terraria = candidates
        .iter()
        .find(|c| c["canonicalId"] == "steam:105600")
        .expect("Terraria");
    assert_eq!(terraria["title"], "Terraria");
    assert!(terraria["releaseYear"].as_u64().is_some());
    assert!(!terraria["tags"].as_array().unwrap().is_empty());
    assert!(terraria["artwork"]["coverUrl"].as_str().is_some());
    assert!(terraria["artwork"]["capsuleUrl"].as_str().is_some());

    // The second time it comes from the data folder.
    assert_eq!(ask(&line), found);
    assert!(dir.0.join("cache").is_dir());
}

#[test]
#[ignore = "needs the internet"]
fn live_discover_lists_the_tags() {
    pause();
    let dir = DataDir::new("live-tags");
    let found = ask(&tags_request(&dir.0));
    assert_groups(&found);
    let groups = found["groups"].as_array().unwrap();
    assert_eq!(groups.len(), 2);
    let mut with_art = 0;
    let mut all = 0;
    for group in groups {
        let tags = group["tags"].as_array().unwrap();
        assert!(tags.len() >= 10, "{}", group["id"]);
        all += tags.len();
        with_art += tags.iter().filter(|t| t.get("artUrls").is_some()).count();
    }
    assert!(with_art * 2 > all, "{with_art} of {all} tags have art");
}

#[test]
#[ignore = "needs the internet"]
fn live_discover_lists_the_games_of_a_tag() {
    pause();
    let dir = DataDir::new("live-by-tag");
    let found = ask(&by_tag_request("1625", 10, &dir.0));
    let count = assert_candidates(&found);
    assert!((1..=10).contains(&count), "{count}");
}
