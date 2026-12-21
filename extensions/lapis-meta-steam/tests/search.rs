//! `search`, offline: the games found, in storesearch's order, and what a failing source costs.

mod support;

use serde_json::{json, Value};
use support::search::{
    expected, found, on_items, on_storesearch, search_request, search_transport, POPULARTAGS,
    STORESEARCH,
};
use support::{answer, exchange, ok, result, DataDir, FixtureTransport};

fn search(transport: &FixtureTransport, query: &str, limit: u32, name: &str) -> Value {
    let dir = DataDir::new(name);
    exchange(transport, &search_request(query, limit, &dir.0))
}

fn ids(result: &Value) -> Vec<String> {
    let candidates = result["candidates"].as_array().unwrap();
    let id = |c: &Value| c["canonicalId"].as_str().unwrap().to_owned();
    candidates.iter().map(id).collect()
}

fn asked(transport: &FixtureTransport, prefix: &str) -> usize {
    transport
        .urls()
        .iter()
        .filter(|u| u.starts_with(prefix))
        .count()
}

#[test]
fn celeste_and_terraria_are_found() {
    for (term, id) in [("celeste", "steam:504230"), ("terraria", "steam:105600")] {
        let transport = search_transport();
        let found = result(search(&transport, term, 10, &format!("find-{term}")));
        assert_eq!(found, expected(&format!("expected_search_{term}.json")));
        assert_eq!(ids(&found)[0], id);
        for id in ids(&found) {
            let digits = id.strip_prefix("steam:").unwrap();
            assert!(digits.bytes().all(|b| b.is_ascii_digit()), "{id}");
        }
    }
}

#[test]
fn a_candidate_has_what_steam_knows_of_it() {
    let transport = search_transport();
    let found = result(search(&transport, "terraria", 10, "find-detail"));
    let terraria = &found["candidates"][0];
    assert_eq!(terraria["title"], "Terraria");
    assert_eq!(terraria["releaseYear"], 2011);
    assert!(terraria["tags"].as_array().unwrap().len() >= 5);
    assert!(terraria["shortDescription"].as_str().unwrap().len() > 20);
    for member in ["capsuleUrl", "coverUrl", "headerUrl", "heroUrl"] {
        let url = terraria["artwork"][member].as_str().unwrap();
        assert!(
            url.starts_with("https://shared.fastly.steamstatic.com/"),
            "{url}"
        );
    }
}

#[test]
fn only_apps_are_candidates() {
    let mut search_answer: Value =
        serde_json::from_slice(&found("storesearch_celeste.json")).unwrap();
    let items = search_answer["items"].as_array_mut().unwrap();
    items.insert(
        0,
        json!({"type": "sub", "name": "Celeste Pack", "id": 999, "tiny_image": null}),
    );
    items.insert(
        2,
        json!({"type": "bundle", "name": "Celeste Bundle", "id": 998}),
    );
    let transport = search_transport();
    transport.on(STORESEARCH, "celeste&", vec![ok(search_answer.to_string())]);
    let found = result(search(&transport, "celeste", 10, "find-apps"));
    assert_eq!(found, expected("expected_search_celeste.json"));
    assert!(transport.urls().iter().all(|u| !u.contains("999")));
}

#[test]
fn the_limit_truncates_and_one_items_call_is_made() {
    let transport = search_transport();
    let found = result(search(&transport, "celeste", 2, "find-limit"));
    assert_eq!(ids(&found), ["steam:504230", "steam:1092840"]);
    assert_eq!(transport.urls().len(), 3);
    assert_eq!(asked(&transport, STORESEARCH), 1);
    assert_eq!(asked(&transport, POPULARTAGS), 1);
    assert_eq!(
        asked(
            &transport,
            "https://api.steampowered.com/IStoreBrowseService/"
        ),
        1
    );
}

#[test]
fn a_repeated_hit_is_one_candidate() {
    let mut search_answer: Value =
        serde_json::from_slice(&found("storesearch_terraria.json")).unwrap();
    let first = search_answer["items"][0].clone();
    search_answer["items"].as_array_mut().unwrap().push(first);
    let transport = search_transport();
    transport.on(
        STORESEARCH,
        "terraria&",
        vec![ok(search_answer.to_string())],
    );
    let found = result(search(&transport, "terraria", 10, "find-dup"));
    assert_eq!(found, expected("expected_search_terraria.json"));
}

#[test]
fn nothing_found_is_an_empty_list_after_one_request() {
    for body in [
        r#"{"total":0,"items":[]}"#,
        r#"{"total":0}"#,
        r#"{"items":null}"#,
    ] {
        let transport = search_transport();
        transport.on(STORESEARCH, "celeste&", vec![ok(body)]);
        let found = result(search(&transport, "celeste", 10, "find-none"));
        assert_eq!(found, json!({"candidates": []}));
        assert_eq!(transport.urls().len(), 1);
    }
}

#[test]
fn failing_extras_leave_the_candidates_with_what_the_hit_has() {
    let transport = search_transport();
    on_items(&transport, 105600, vec![answer(500, "")]);
    let found = result(search(&transport, "terraria", 10, "find-items-down"));
    let candidates = found["candidates"].as_array().unwrap();
    assert_eq!(candidates.len(), 3);
    let first = &candidates[0];
    assert_eq!(first["canonicalId"], "steam:105600");
    assert_eq!(first["title"], "Terraria");
    assert!(first["artwork"]["capsuleUrl"]
        .as_str()
        .unwrap()
        .contains("capsule_231x87"));
    assert!(first.get("tags").is_none() && first.get("releaseYear").is_none());

    let transport = search_transport();
    transport.on(POPULARTAGS, "", vec![answer(404, "")]);
    let found = result(search(&transport, "terraria", 10, "find-tags-down"));
    assert_eq!(found["candidates"][0]["releaseYear"], 2011);
    assert!(found["candidates"][0].get("tags").is_none());
}

#[test]
fn an_item_steam_does_not_know_still_has_its_hit() {
    let transport = search_transport();
    let unknown = json!({"response": {"store_items": [{"id": 105600, "success": 15}]}});
    on_items(&transport, 105600, vec![ok(unknown.to_string())]);
    let found = result(search(&transport, "terraria", 1, "find-unknown"));
    assert_eq!(found["candidates"][0]["title"], "Terraria");
    assert!(found["candidates"][0].get("releaseYear").is_none());
}

#[test]
fn a_failing_storesearch_is_the_error_of_steam() {
    for (status, code, retryable) in [
        (429, "steam.rate-limited", true),
        (503, "steam.unavailable", true),
        (403, "steam.bad-response", false),
    ] {
        let transport = search_transport();
        on_storesearch(&transport, "celeste", vec![answer(status, "")]);
        let response = search(&transport, "celeste", 10, "find-down");
        assert_eq!(response["error"]["code"], -32000, "{response}");
        assert_eq!(response["error"]["data"]["code"], code);
        assert_eq!(response["error"]["data"]["retryable"], retryable);
    }
    let transport = search_transport();
    on_storesearch(&transport, "celeste", vec![ok("[1, 2]")]);
    let response = search(&transport, "celeste", 10, "find-garbled");
    assert_eq!(response["error"]["data"]["code"], "steam.bad-response");
}

#[test]
fn wrong_requests_are_refused_before_any_request() {
    let transport = FixtureTransport::default();
    let dir = DataDir::new("find-bad");
    let line = |query: &str, limit: Value| {
        let mut request: Value = serde_json::from_str(&search_request(query, 1, &dir.0)).unwrap();
        request["params"]["limit"] = limit;
        format!("{request}\n")
    };
    let long = "x".repeat(201);
    let lines = [
        line("", json!(5)),
        line("  \t", json!(5)),
        line(&long, json!(5)),
        line("a", json!(0)),
        line("a", json!(51)),
        line("a", json!("5")),
    ];
    for line in lines {
        let response = exchange(&transport, &line);
        assert_eq!(response["error"]["code"], -32602, "{line}");
        assert_eq!(response["error"]["data"]["code"], "steam.bad-request");
    }
    let unknown = search_request("a", 1, &dir.0).replace("\"search\"", "\"acquire\"");
    let response = exchange(&transport, &unknown);
    assert_eq!(response["error"]["code"], -32601);
    assert!(response["error"]["data"]["code"].is_null());
    assert!(transport.urls().is_empty());
}
