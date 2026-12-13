//! Achievements with a Web API key: the keyed endpoints first, the keyless one when they
//! fail and for what they leave blank.

mod support;

use serde_json::{json, Value};
use support::{
    answer, celeste, describe, describe_in, exchange, fixture, fixture_json, list, ok, output,
    params, request, result, terraria, DataDir, FixtureTransport, ACHIEVEMENTS, FAKE_KEY,
    PERCENTAGES, SCHEMA,
};

const SCHEMA_ICONS: &str = "https://steamcdn-a.akamaihd.net/";
const KEYLESS_ICONS: &str = "https://shared.akamai.steamstatic.com/";

fn assert_icons(description: &Value, host: &str) {
    let achievements = list(description, "achievements");
    assert_eq!(achievements.len(), 3);
    for achievement in achievements {
        for icon in ["icon", "iconLocked"] {
            let url = achievement[icon]["remoteUrl"].as_str().unwrap();
            assert!(url.starts_with(host), "{url}");
        }
    }
}

fn asked(transport: &FixtureTransport, endpoint: &str) -> usize {
    let urls = transport.urls();
    urls.iter().filter(|u| u.starts_with(endpoint)).count()
}

/// Terraria with the keyless achievements refused.
fn keyless_fails() -> FixtureTransport {
    let transport = terraria();
    transport.achievements(105600, vec![answer(400, "")]);
    transport.on(PERCENTAGES, "", vec![ok("{}")]);
    transport
}

/// Terraria's error for a configured key.
fn keyed_error(transport: &FixtureTransport, folder: &str) -> Value {
    let dir = DataDir::with_key(folder, FAKE_KEY);
    let line = request(params("steam:105600", "en", &dir.0));
    exchange(transport, &line)["error"]["data"].take()
}

#[test]
fn a_key_reads_the_schema_first() {
    let transport = terraria();
    transport.keyed(105600);
    let dir = DataDir::with_key("first", FAKE_KEY);
    let description = describe_in(&transport, 105600, "en", &dir);

    assert_icons(&description, SCHEMA_ICONS);
    let first = &description["achievements"][0];
    assert_eq!(first["name"], "Timber!!");
    assert_eq!(first["globalPercent"], 87.1);
    // Nothing was left blank.
    assert_eq!(asked(&transport, ACHIEVEMENTS), 0);
    for (url, follow_redirects) in transport.requests.lock().unwrap().iter() {
        let keyed = url.starts_with(SCHEMA);
        assert_eq!(url.contains(FAKE_KEY), keyed, "{url}");
        assert!(!(keyed && *follow_redirects));
    }
}

#[test]
fn hidden_descriptions_come_from_the_keyless_endpoint() {
    let transport = celeste();
    transport.keyed(504230);
    let dir = DataDir::with_key("hidden", FAKE_KEY);
    let description = describe_in(&transport, 504230, "de", &dir);

    assert_icons(&description, SCHEMA_ICONS);
    let keyless = fixture_json("504230/achievements.json");
    let keyless = keyless["response"]["achievements"].as_array().unwrap();
    for (got, expected) in list(&description, "achievements").iter().zip(keyless) {
        assert_eq!(got["apiName"], expected["internal_name"]);
        assert_eq!(got["description"], expected["localized_desc"]);
    }
    assert_eq!(description["achievements"][0]["globalPercent"], 34.5);

    let urls = transport.urls();
    let position = |endpoint| urls.iter().position(|u| u.starts_with(endpoint));
    let schema = position(SCHEMA).unwrap();
    assert!(urls[schema].contains("&l=german&"), "not asked in German");
    assert!(schema < position(ACHIEVEMENTS).unwrap());
    assert_eq!(asked(&transport, ACHIEVEMENTS), 1);
}

#[test]
fn a_blank_name_and_rarity_are_filled_in_too() {
    let mut schema = fixture_json("105600/schema.json");
    let entry = &mut schema["game"]["availableGameStats"]["achievements"][0];
    entry["displayName"] = json!(" ");
    entry["description"] = json!("Keyed words win.");
    let transport = terraria();
    transport.keyed(105600);
    transport.on(SCHEMA, "", vec![ok(schema.to_string())]);
    transport.on(PERCENTAGES, "", vec![answer(403, "{}")]);
    let dir = DataDir::with_key("fill", FAKE_KEY);
    let description = describe_in(&transport, 105600, "en", &dir);

    let first = &description["achievements"][0];
    assert_eq!(first["name"], "Timber!!");
    assert_eq!(first["description"], "Keyed words win.");
    assert_eq!(first["globalPercent"], 87.0);
    assert_icons(&description, SCHEMA_ICONS);
}

#[test]
fn filling_in_may_fail_without_losing_the_schema() {
    let transport = celeste();
    transport.keyed(504230);
    transport.achievements(504230, vec![answer(503, "")]);
    let dir = DataDir::with_key("no-fill", FAKE_KEY);
    let description = describe_in(&transport, 504230, "de", &dir);
    assert_icons(&description, SCHEMA_ICONS);
    assert!(description["achievements"][1].get("description").is_none());
}

#[test]
fn the_schema_is_read_as_it_is() {
    let transport = keyless_fails();
    transport.on(SCHEMA, "", vec![ok(fixture("errors/schema.json"))]);
    let percentages = ok(fixture("errors/percentages.json"));
    transport.on(PERCENTAGES, "", vec![percentages]);
    let dir = DataDir::with_key("schema", FAKE_KEY);
    let description = describe_in(&transport, 105600, "en", &dir);

    let icon = |name: &str| {
        let url = format!("https://example.invalid/icons/{name}.jpg");
        json!({"kind": "Icon", "remoteUrl": url})
    };
    // A plain http icon is not taken.
    let expected = json!([
        {"apiName": "FIRST", "name": "First", "description": "The first.", "hidden": false,
         "globalPercent": 87.0, "icon": icon("first"), "iconLocked": icon("first_gray")},
        {"apiName": "SECRET", "name": "Secret", "hidden": true,
         "globalPercent": 3.5, "icon": icon("secret")},
    ]);
    assert_eq!(description["achievements"], expected);
}

#[test]
fn rarity_that_cannot_be_read_is_left_out() {
    let transport = keyless_fails();
    transport.on(SCHEMA, "", vec![ok(fixture("errors/schema.json"))]);
    transport.on(PERCENTAGES, "", vec![answer(403, "{}")]);
    let dir = DataDir::with_key("no-rarity", FAKE_KEY);
    let description = describe_in(&transport, 105600, "en", &dir);
    let first = &description["achievements"][0];
    assert_eq!(first["name"], "First");
    assert!(first.get("globalPercent").is_none());
}

#[test]
fn a_failing_keyed_request_falls_back_to_the_keyless_one() {
    let answers = [
        answer(401, ""),
        answer(403, ""),
        answer(429, ""),
        answer(500, ""),
        answer(200, "garbage"),
        answer(200, "{\"game\":{}}"),
    ];
    let dir = DataDir::with_key("fallback", FAKE_KEY);
    for schema in answers {
        let status = schema.status;
        let transport = terraria();
        transport.on(SCHEMA, "", vec![schema]);
        let line = request(params("steam:105600", "en", &dir.0));
        let written = output(&transport, &line);
        assert!(!written.contains(FAKE_KEY), "{status}: the key is shown");
        let description = result(serde_json::from_str(&written).unwrap());
        assert_icons(&description, KEYLESS_ICONS);
        assert_eq!(asked(&transport, SCHEMA), 1, "{status}");
    }
}

#[test]
fn without_a_key_a_lasting_failure_says_to_add_one() {
    let transport = keyless_fails();
    let response = describe(&transport, 105600, "en");
    let data = &response["error"]["data"];
    assert_eq!(data["code"], "steam.achievements-unavailable");
    assert_eq!(data["retryable"], false);
    assert!(data["action"].as_str().unwrap().starts_with("Add "));
    assert_eq!(asked(&transport, SCHEMA), 0);
}

#[test]
fn a_refused_key_is_to_be_checked() {
    for status in [401, 403] {
        let transport = keyless_fails();
        transport.on(SCHEMA, "", vec![answer(status, "")]);
        let data = keyed_error(&transport, "refused");
        assert_eq!(data["code"], "steam.achievements-unavailable");
        assert_eq!(data["retryable"], false);
        assert!(data["action"].as_str().unwrap().starts_with("Check "));
        assert_eq!(asked(&transport, SCHEMA), 1);
    }
}

#[test]
fn a_key_that_was_not_refused_is_not_blamed() {
    // Accepted but listing nothing, then two answers that say nothing about the key.
    let answers = [
        answer(200, "{\"game\":{}}"),
        answer(200, "garbage"),
        answer(400, "{}"),
    ];
    for schema in answers {
        let transport = keyless_fails();
        transport.on(SCHEMA, "", vec![schema]);
        let data = keyed_error(&transport, "not-refused");
        assert_eq!(data["code"], "steam.achievements-unavailable");
        assert_eq!(data["retryable"], false);
        assert!(data.get("action").is_none(), "{data}");
        assert_eq!(asked(&transport, SCHEMA), 1);
    }
}

#[test]
fn a_passing_failure_of_either_is_worth_another_try() {
    let cases = [
        (answer(429, ""), answer(400, ""), "steam.rate-limited"),
        (answer(500, ""), answer(400, ""), "steam.unavailable"),
        (answer(403, ""), answer(503, ""), "steam.unavailable"),
    ];
    for (schema, keyless, code) in cases {
        let transport = terraria();
        transport.on(SCHEMA, "", vec![schema]);
        transport.achievements(105600, vec![keyless]);
        let data = keyed_error(&transport, "passing");
        assert_eq!(data["code"], code);
        assert_eq!(data["retryable"], true);
    }
}

#[test]
fn a_lasting_failure_is_nothing_for_a_game_without_achievements() {
    let mut page: Value = fixture_json("105600/appdetails.json");
    page["105600"]["data"]["achievements"] = Value::Null;

    let transport = keyless_fails();
    transport.page(105600, vec![ok(page.to_string())]);
    let description = result(describe(&transport, 105600, "en"));
    assert!(description.get("achievements").is_none());

    transport.on(SCHEMA, "", vec![answer(500, "")]);
    let dir = DataDir::with_key("none", FAKE_KEY);
    let description = describe_in(&transport, 105600, "en", &dir);
    assert!(description.get("achievements").is_none());
}
