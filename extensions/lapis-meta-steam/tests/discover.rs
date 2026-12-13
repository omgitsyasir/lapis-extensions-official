//! `discover`, offline: the tags with their art, and the games of one tag.

mod support;

use std::collections::HashSet;

use serde_json::{json, Value};
use support::search::{
    by_tag_request, by_tag_transport, discover_transport, expected, names_transport, tags_request,
    QUERY,
};
use support::{answer, exchange, result, DataDir, FixtureTransport};

fn tags(transport: &FixtureTransport, dir: &DataDir) -> Value {
    result(exchange(transport, &tags_request(&dir.0)))
}

#[test]
fn the_tags_are_the_curated_groups_with_art() {
    let transport = discover_transport();
    let dir = DataDir::new("tags");
    let found = tags(&transport, &dir);
    assert_eq!(found, expected("expected_discover_tags.json"));

    let groups = found["groups"].as_array().unwrap();
    assert_eq!(groups.len(), 2);
    assert_eq!(
        (
            groups[0]["id"].as_str(),
            groups[0]["title"].as_str(),
            groups[0]["kind"].as_str()
        ),
        (Some("themes-moods"), Some("Themes & Moods"), Some("mood"))
    );
    assert_eq!(
        (
            groups[1]["id"].as_str(),
            groups[1]["title"].as_str(),
            groups[1]["kind"].as_str()
        ),
        (Some("genres"), Some("Genres"), Some("genre"))
    );
    let names = |group: &Value| -> Vec<String> {
        let tags = group["tags"].as_array().unwrap();
        tags.iter()
            .map(|t| t["name"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(
        names(&groups[0])[..3],
        ["Atmospheric", "Fantasy", "Relaxing"]
    );
    assert_eq!(names(&groups[1])[..3], ["Action", "Adventure", "RPG"]);
    assert_eq!((names(&groups[0]).len(), names(&groups[1]).len()), (14, 14));
    assert_eq!(groups[1]["tags"][7]["id"], "1625");
    for group in groups {
        for tag in group["tags"].as_array().unwrap() {
            let art: Vec<_> = tag["artUrls"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or(&[])
                .to_vec();
            let distinct: HashSet<_> = art.iter().collect();
            assert!(art.len() <= 4 && distinct.len() == art.len(), "{tag}");
            let https = |u: &Value| u.as_str().unwrap().starts_with("https://");
            assert!(art.iter().all(https), "{tag}");
        }
    }
}

#[test]
fn a_cold_call_is_polite_and_a_warm_one_asks_nothing() {
    let transport = discover_transport();
    let dir = DataDir::new("tags-polite");
    let first = tags(&transport, &dir);
    let cold = transport.urls().len();
    assert!((1..=15).contains(&cold), "{cold}");
    assert_eq!(
        transport
            .urls()
            .iter()
            .filter(|u| u.starts_with(QUERY))
            .count(),
        cold - 1
    );
    let second = tags(&transport, &dir);
    assert_eq!(transport.urls().len(), cold);
    assert_eq!(first, second);
}

#[test]
fn a_failing_query_only_shortens_the_art() {
    let transport = names_transport();
    transport.on(QUERY, "", vec![answer(500, "")]);
    let dir = DataDir::new("tags-down");
    let found = tags(&transport, &dir);
    let groups = found["groups"].as_array().unwrap();
    assert_eq!(groups.len(), 2);
    for group in groups {
        let tags = group["tags"].as_array().unwrap();
        assert_eq!(tags.len(), 14);
        assert!(tags
            .iter()
            .all(|t| t.get("artUrls").is_none() && t.get("gameCount").is_none()));
    }
    // Each failing query is tried three times, but it is still only 15 different asks.
    let asks: HashSet<_> = transport.urls().into_iter().collect();
    assert!(asks.len() <= 15, "{}", asks.len());

    let transport = discover_transport();
    transport.on(QUERY, "%22tagids%22%3A%5B19%2C", vec![answer(500, "")]);
    for tag in [19, 21, 122, 9, 599, 597] {
        transport.on(
            QUERY,
            &format!("%22tagids%22%3A%5B{tag}%5D"),
            vec![answer(500, "")],
        );
    }
    let dir = DataDir::new("tags-genres-down");
    let found = tags(&transport, &dir);
    assert_eq!(
        found["groups"][0],
        expected("expected_discover_tags.json")["groups"][0]
    );
    assert_eq!(found["groups"][1]["tags"].as_array().unwrap().len(), 14);
}

#[test]
fn a_tag_has_a_count_when_its_own_query_was_made() {
    let transport = discover_transport();
    let found = tags(&transport, &DataDir::new("tags-count"));
    let themes = found["groups"][0]["tags"].as_array().unwrap();
    let retro = themes.iter().find(|t| t["name"] == "Retro").unwrap();
    assert!(retro["gameCount"].as_u64().unwrap() > 1000);
    let atmospheric = &themes[0];
    assert!(atmospheric.get("gameCount").is_none());
    assert_eq!(atmospheric["artUrls"].as_array().unwrap().len(), 4);
}

#[test]
fn the_games_of_a_tag_are_candidates() {
    let transport = by_tag_transport();
    let dir = DataDir::new("by-tag");
    let found = result(exchange(&transport, &by_tag_request("1625", 12, &dir.0)));
    assert_eq!(found, expected("expected_discover_bytag_1625.json"));
    let candidates = found["candidates"].as_array().unwrap();
    assert_eq!(candidates.len(), 12);
    assert!(candidates
        .iter()
        .any(|c| c["canonicalId"] == "steam:504230"));
    assert!(candidates
        .iter()
        .all(|c| c["tags"].as_array().is_some_and(|t| t.len() > 2)));

    let fewer = result(exchange(&transport, &by_tag_request("1625", 5, &dir.0)));
    assert_eq!(fewer["candidates"].as_array().unwrap().len(), 5);
}

#[test]
fn wrong_discover_requests_are_refused_before_any_request() {
    let transport = FixtureTransport::default();
    let dir = DataDir::new("discover-bad");
    let mut lines = vec![
        by_tag_request("abc", 5, &dir.0),
        by_tag_request("1;2", 5, &dir.0),
        by_tag_request("", 5, &dir.0),
        by_tag_request("4294967296", 5, &dir.0),
        by_tag_request("1625", 0, &dir.0),
        by_tag_request("1625", 51, &dir.0),
        tags_request(&dir.0).replace("\"tags\"", "\"all\""),
    ];
    let mut missing: Value = serde_json::from_str(&by_tag_request("1625", 5, &dir.0)).unwrap();
    missing["params"].as_object_mut().unwrap().remove("tagId");
    lines.push(format!("{missing}\n"));
    let mut number: Value = serde_json::from_str(&by_tag_request("1625", 5, &dir.0)).unwrap();
    number["params"]["tagId"] = json!(1625);
    lines.push(format!("{number}\n"));
    for line in lines {
        let response = exchange(&transport, &line);
        assert_eq!(response["error"]["code"], -32602, "{line}");
        assert_eq!(response["error"]["data"]["code"], "steam.bad-request");
    }
    assert!(transport.urls().is_empty());
}
