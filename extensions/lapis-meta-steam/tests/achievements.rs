//! Achievements: the keyless endpoint, and the keyed fallback when it fails.

mod support;

use serde_json::{json, Value};
use support::{
    answer, celeste, describe, exchange, fixture, ok, params, request, result, terraria, DataDir,
    FixtureTransport, PERCENTAGES, SCHEMA,
};

const FAKE_KEY: &str = "0123456789abcdef0123456789abcdef";

fn with_achievements(body: impl Into<Vec<u8>>) -> Value {
    let transport = terraria();
    transport.achievements(105600, vec![ok(body)]);
    result(describe(&transport, 105600, "en"))
}

/// Terraria with the keyless achievements refused and the keyed schema answering.
fn keyless_fails() -> FixtureTransport {
    let transport = terraria();
    transport.achievements(105600, vec![answer(400, "")]);
    transport.on(SCHEMA, "", vec![ok(fixture("errors/schema.json"))]);
    transport.on(
        PERCENTAGES,
        "",
        vec![ok(fixture("errors/percentages.json"))],
    );
    transport
}

fn describe_with(transport: &FixtureTransport, dir: &DataDir) -> Value {
    let line = request(params("steam:105600", "en", &dir.0));
    exchange(transport, &line)
}

#[test]
fn hidden_achievements_keep_their_texts() {
    let description = result(describe(&celeste(), 504230, "en"));
    let achievements = description["achievements"].as_array().unwrap();
    let hidden: Vec<_> = achievements
        .iter()
        .map(|a| (a["apiName"].as_str().unwrap(), a["hidden"] == true))
        .collect();
    assert_eq!(hidden, [("CH7", false), ("CH1", true), ("CH2", true)]);
    assert!(achievements[1]["description"].is_string());
    assert_eq!(achievements[0]["globalPercent"], 34.6);
    let icon = achievements[0]["icon"]["remoteUrl"].as_str().unwrap();
    assert!(icon.ends_with("/apps/504230/f8563120e18b88ff7e31b03ff6fcb61c5553b1ac.jpg"));
}

#[test]
fn a_game_without_achievements_sends_none() {
    let description = with_achievements(fixture("errors/achievements_none.json"));
    assert!(description.get("achievements").is_none());
}

#[test]
fn repeats_and_unusable_values_are_left_out() {
    let entry = |name: &str, percent: &str| {
        json!({"internal_name": name, "localized_name": " ", "localized_desc": "",
               "icon": "../x.jpg", "player_percent_unlocked": percent})
    };
    let list = [
        entry("A", "NaN"),
        entry("A", "5"),
        entry("", "5"),
        entry(&"n".repeat(257), "5"),
        entry("B", "100.5"),
        entry("C", "-1"),
        entry("D", "inf"),
    ];
    let body = json!({"response": {"achievements": list}}).to_string();
    let description = with_achievements(body);
    let expected: Vec<_> = ["A", "B", "C", "D"]
        .iter()
        .map(|n| json!({"apiName": n, "name": n, "hidden": false}))
        .collect();
    assert_eq!(description["achievements"], Value::from(expected));
}

#[test]
fn without_a_key_a_lasting_failure_says_what_to_do() {
    let transport = keyless_fails();
    let response = describe(&transport, 105600, "en");
    let data = &response["error"]["data"];
    assert_eq!(data["code"], "steam.achievements-unavailable");
    assert_eq!(data["retryable"], false);
    assert!(data["action"].as_str().unwrap().contains("webApiKey"));
    assert!(transport.urls().iter().all(|url| !url.starts_with(SCHEMA)));
}

#[test]
fn a_lasting_failure_is_nothing_for_a_game_without_achievements() {
    let transport = keyless_fails();
    let mut page: Value = support::fixture_json("105600/appdetails.json");
    page["105600"]["data"]["achievements"] = Value::Null;
    transport.page(105600, vec![ok(page.to_string())]);
    let description = result(describe(&transport, 105600, "en"));
    assert!(description.get("achievements").is_none());
}

#[test]
fn a_key_reads_the_schema_instead() {
    let transport = keyless_fails();
    let dir = DataDir::with_key("schema", FAKE_KEY);
    let description = result(describe_with(&transport, &dir));

    let icon = |name: &str| {
        let url = format!("https://example.invalid/icons/{name}.jpg");
        json!({"kind": "Icon", "remoteUrl": url})
    };
    let expected = json!([
        {"apiName": "FIRST", "name": "First", "description": "The first.", "hidden": false,
         "globalPercent": 87.0, "icon": icon("first"), "iconLocked": icon("first_gray")},
        {"apiName": "SECRET", "name": "Secret", "hidden": true,
         "globalPercent": 3.5, "icon": icon("secret")},
    ]);
    assert_eq!(description["achievements"], expected);

    for (url, follow_redirects) in transport.requests.borrow().iter() {
        let keyed = url.starts_with(SCHEMA);
        assert_eq!(url.contains(FAKE_KEY), keyed, "{url}");
        assert!(!(keyed && *follow_redirects));
    }
}

#[test]
fn a_refused_key_is_as_good_as_none() {
    let transport = keyless_fails();
    transport.on(SCHEMA, "", vec![answer(403, "")]);
    let dir = DataDir::with_key("refused", FAKE_KEY);
    let response = describe_with(&transport, &dir);
    assert_eq!(
        response["error"]["data"]["code"],
        "steam.achievements-unavailable"
    );
}

#[test]
fn rarity_that_cannot_be_read_is_left_out() {
    let transport = keyless_fails();
    transport.on(PERCENTAGES, "", vec![answer(403, "{}")]);
    let dir = DataDir::with_key("no-rarity", FAKE_KEY);
    let description = result(describe_with(&transport, &dir));
    let first = &description["achievements"][0];
    assert_eq!(first["name"], "First");
    assert!(first.get("globalPercent").is_none());
}
