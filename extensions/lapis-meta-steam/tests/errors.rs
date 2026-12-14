//! What the host is told when a request is wrong or Steam fails.

mod support;

use std::path::Path;
use std::time::Duration;

use serde_json::{json, Value};
use support::{
    answer, describe, exchange, fixture, ok, output, params, request, result, terraria, DataDir,
    FixtureTransport, SCHEMA,
};

fn assert_error(response: &Value, rpc: i64, code: &str, retryable: bool) {
    let error = &response["error"];
    assert_eq!(error["code"], rpc, "{response}");
    assert_eq!(error["data"]["code"], code, "{response}");
    assert_eq!(error["data"]["retryable"], retryable, "{response}");
    assert!(!error["message"].as_str().unwrap().contains("http"));
    assert!(response.get("result").is_none());
}

#[test]
fn wrong_requests_are_refused_without_asking_steam() {
    let none = FixtureTransport::default();
    let dir = Path::new("unused");
    let with = |member: &str, value: Value| {
        let mut params = params("steam:1", "en", dir);
        params[member] = value;
        request(params)
    };
    let cases = [
        ("not json\n".to_owned(), -32700, "steam.bad-request"),
        ("[]\n".to_owned(), -32700, "steam.bad-request"),
        (
            "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"describe\"}\n".to_owned(),
            -32700,
            "steam.bad-request",
        ),
        (request(json!({})), -32602, "steam.bad-request"),
        (
            with("protocolVersion", json!(2)),
            -32602,
            "steam.bad-request",
        ),
        (
            with("capability", json!("metadata:gog")),
            -32602,
            "steam.bad-request",
        ),
        (
            with("canonicalId", json!("gog:1")),
            -32602,
            "steam.unsupported-game",
        ),
        (
            with("canonicalId", json!("steam:abc")),
            -32602,
            "steam.unsupported-game",
        ),
    ];
    for (line, rpc, code) in cases {
        assert_error(&exchange(&none, &line), rpc, code, false);
    }
    assert!(none.urls().is_empty());
}

#[test]
fn an_app_nothing_knows_is_not_found() {
    let transport = terraria();
    transport.page(105600, vec![ok(fixture("errors/appdetails_missing.json"))]);
    let unknown = json!({"response": {"store_items": [{"id": 105600, "success": 15}]}});
    transport.item(105600, vec![ok(unknown.to_string())]);
    let none = fixture("errors/achievements_none.json");
    transport.achievements(105600, vec![ok(none)]);
    let response = describe(&transport, 105600, "en");
    assert_error(&response, -32000, "steam.not-found", false);
}

#[test]
fn an_app_without_a_store_page_is_described_from_the_rest() {
    let transport = terraria();
    transport.page(105600, vec![ok(fixture("errors/appdetails_missing.json"))]);
    let description = result(describe(&transport, 105600, "en"));
    assert_eq!(description["metadata"]["platforms"][1], "macos");
    assert_eq!(description["artwork"][0]["kind"], "Poster");
    assert!(description["achievements"].is_array());
    assert!(description.get("dlc").is_none());
}

#[test]
fn nothing_while_a_source_is_down_is_not_called_not_found() {
    let transport = terraria();
    transport.page(105600, vec![ok(fixture("errors/appdetails_missing.json"))]);
    transport.item(105600, vec![answer(503, "")]);
    let none = fixture("errors/achievements_none.json");
    transport.achievements(105600, vec![ok(none)]);
    let response = describe(&transport, 105600, "en");
    assert_error(&response, -32000, "steam.unavailable", true);
}

#[test]
fn passing_failures_are_retried() {
    let limited = |seconds| {
        let mut response = answer(429, "");
        response.retry_after = Some(Duration::from_secs(seconds));
        response
    };
    let page = || ok(fixture("105600/appdetails.json"));

    let transport = terraria();
    transport.page(105600, vec![limited(2), answer(500, ""), page()]);
    result(describe(&transport, 105600, "en"));

    let transport = terraria();
    transport.page(105600, vec![limited(60), page()]);
    let response = describe(&transport, 105600, "en");
    assert_error(&response, -32000, "steam.rate-limited", true);
    assert_eq!(transport.urls().len(), 1);
}

#[test]
fn the_store_page_and_achievements_are_required() {
    for broken_page in [true, false] {
        let transport = terraria();
        let down = vec![answer(502, "")];
        if broken_page {
            transport.page(105600, down);
        } else {
            transport.achievements(105600, down);
        }
        let response = describe(&transport, 105600, "en");
        assert_error(&response, -32000, "steam.unavailable", true);
    }
}

#[test]
fn an_answer_that_makes_no_sense_is_reported() {
    for body in ["null", "<html>", "{}"] {
        let transport = terraria();
        transport.page(105600, vec![ok(body)]);
        let response = describe(&transport, 105600, "en");
        assert_error(&response, -32000, "steam.bad-response", false);
    }
}

#[test]
fn other_sources_only_take_their_part_away() {
    let transport = terraria();
    transport.item(105600, vec![answer(500, "")]);
    transport.dlc(409210, vec![ok("garbage")]);
    transport.logo(105600, 404);
    let description = result(describe(&transport, 105600, "en"));
    assert!(description.get("dlc").is_none());
    let kinds: Vec<_> = description["artwork"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["Header", "Screenshot", "Screenshot"]);
    assert!(description["metadata"].get("releasedOn").is_none());
    assert!(description["achievements"].is_array());
}

#[test]
fn a_key_is_in_no_output() {
    let key = "fedcba9876543210fedcba9876543210";
    let dir = DataDir::with_key("hidden", key);
    let answers = [
        answer(302, ""),
        answer(400, "{}"),
        answer(401, ""),
        answer(403, ""),
        answer(429, ""),
        answer(500, ""),
        answer(200, "garbage"),
        answer(200, "{\"game\":{}}"),
    ];
    for schema in answers {
        // With the keyless call answering, then failing as well.
        for keyless_fails in [false, true] {
            let transport = terraria();
            if keyless_fails {
                transport.achievements(105600, vec![answer(400, "")]);
            }
            transport.on(SCHEMA, "", vec![schema.clone()]);
            let line = request(params("steam:105600", "en", &dir.0));
            assert!(!output(&transport, &line).contains(key));
            assert!(transport.urls().iter().any(|url| url.contains(key)));
        }
    }
}

#[test]
fn an_unknown_method_is_a_plain_method_not_found() {
    let none = FixtureTransport::default();
    for method in ["acquire", "version"] {
        let line = format!("{{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"{method}\"}}\n");
        let response = exchange(&none, &line);
        assert_eq!(response["error"]["code"], -32601, "{response}");
        assert!(response["error"].get("data").is_none(), "{response}");
        assert_eq!(response["error"]["message"], "method not found");
        assert!(response.get("result").is_none());
    }
    assert!(none.urls().is_empty());
}
