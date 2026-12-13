//! Achievements without a key, and what is made of entries from either source.

mod support;

use serde_json::{json, Value};
use support::{
    celeste, describe, describe_in, fixture, ok, result, terraria, DataDir, FAKE_KEY, SCHEMA,
};

fn with_achievements(body: impl Into<Vec<u8>>) -> Value {
    let transport = terraria();
    transport.achievements(105600, vec![ok(body)]);
    result(describe(&transport, 105600, "en"))
}

fn named(names: &[&str]) -> Value {
    let plain = |n: &&str| json!({"apiName": n, "name": n, "hidden": false});
    names.iter().map(plain).collect()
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
        entry("  ", "5"),
        entry(&"n".repeat(257), "5"),
        entry("B", "100.5"),
        entry("C", "-1"),
        entry("D", "inf"),
    ];
    let body = json!({"response": {"achievements": list}}).to_string();
    let description = with_achievements(body);
    assert_eq!(description["achievements"], named(&["A", "B", "C", "D"]));
}

#[test]
fn a_null_name_loses_only_its_own_entry() {
    let list = json!([
        {"internal_name": "A"},
        {"internal_name": null, "localized_name": "Nameless"},
        {"internal_name": "B", "localized_name": null, "localized_desc": null},
    ]);
    let body = json!({"response": {"achievements": list}}).to_string();
    let description = with_achievements(body);
    assert_eq!(description["achievements"], named(&["A", "B"]));
}

#[test]
fn the_same_holds_for_the_keyed_schema() {
    let list = json!([
        {"name": "A", "displayName": "  "},
        {"name": null, "displayName": "Nameless"},
        {"name": "  ", "displayName": "Blank"},
        {"name": "", "displayName": "Empty"},
        {"name": "B", "displayName": null},
    ]);
    let body = json!({"game": {"availableGameStats": {"achievements": list}}}).to_string();
    let transport = terraria();
    transport.keyed(105600);
    transport.on(SCHEMA, "", vec![ok(body)]);
    let dir = DataDir::with_key("blank", FAKE_KEY);
    let description = describe_in(&transport, 105600, "en", &dir);
    assert_eq!(description["achievements"], named(&["A", "B"]));
}
