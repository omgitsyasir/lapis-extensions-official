//! `event` params to typed events (the P8-core-02 contract shapes).

use std::collections::BTreeMap;

use lapis_discord::contract::events::{parse, Parsed, ServiceEvent};
use serde_json::json;

fn event(params: serde_json::Value) -> ServiceEvent {
    match parse(&params) {
        Parsed::Event(e) => e,
        other => panic!("{params} parsed as {other:?}"),
    }
}

fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

#[test]
fn run_started_parses_pids_time_and_attributes() {
    let e = event(
        json!({"type": "runStarted", "gameId": "g", "runId": "r", "pids": [10, 11],
                         "startedAtMs": 1_700_000_000_000u64, "attributes": {"private": "true"}}),
    );
    assert_eq!(
        e,
        ServiceEvent::RunStarted {
            game_id: "g".into(),
            run_id: "r".into(),
            pids: vec![10, 11],
            started_at_ms: 1_700_000_000_000,
            attributes: map(&[("private", "true")]),
        }
    );
    // `attributes` absent reads as empty.
    let e = event(
        json!({"type": "runStarted", "gameId": "g", "runId": "r", "pids": [],
                         "startedAtMs": 5}),
    );
    assert!(matches!(e, ServiceEvent::RunStarted { attributes, .. } if attributes.is_empty()));
}

#[test]
fn every_contract_event_type_parses() {
    let cases = [
        json!({"type": "runPidsChanged", "gameId": "g", "runId": "r", "pids": [1]}),
        json!({"type": "runEnded", "gameId": "g", "runId": "r", "endedAtMs": 9, "sessionSeconds": 3}),
        json!({"type": "runAttributesChanged", "gameId": "g", "runId": "r", "attributes": {}}),
        json!({"type": "richPresence", "gameId": "g", "runId": "r", "platform": "steam",
               "status": "Menu", "fields": {"steam_display": "#Main"}}),
        json!({"type": "achievementUnlocked", "gameId": "g", "apiName": "ACH_1",
               "displayName": "First", "unlockedAtMs": 7, "source": "steam"}),
        json!({"type": "gameChanged", "gameId": "g"}),
        json!({"type": "gameExtensionSettingsChanged", "gameId": "g", "extensionId": "lapis-discord"}),
        json!({"type": "eventsDropped", "count": 12}),
    ];
    let parsed: Vec<_> = cases.into_iter().map(event).collect();
    assert_eq!(
        parsed[1],
        ServiceEvent::RunEnded {
            game_id: "g".into(),
            run_id: "r".into(),
            ended_at_ms: 9,
            session_seconds: 3
        }
    );
    assert_eq!(
        parsed[3],
        ServiceEvent::RichPresence {
            game_id: "g".into(),
            run_id: "r".into(),
            platform: "steam".into(),
            status: Some("Menu".into()),
            fields: map(&[("steam_display", "#Main")]),
        }
    );
    assert_eq!(
        parsed[4],
        ServiceEvent::AchievementUnlocked {
            game_id: "g".into(),
            api_name: "ACH_1".into(),
            display_name: Some("First".into()),
            unlocked_at_ms: 7,
            source: Some("steam".into()),
        }
    );
    assert_eq!(parsed[7], ServiceEvent::EventsDropped { count: 12 });
    assert!(matches!(parsed[0], ServiceEvent::RunPidsChanged { ref pids, .. } if pids == &[1]));
    assert!(matches!(parsed[5], ServiceEvent::GameChanged { .. }));
    assert!(matches!(
        parsed[6],
        ServiceEvent::GameExtensionSettingsChanged { .. }
    ));
}

#[test]
fn missing_or_mistyped_required_member_ignores_the_event() {
    let cases = [
        json!({"type": "runStarted", "gameId": "g", "runId": "r", "pids": [1]}),
        json!({"type": "runStarted", "gameId": "g", "runId": "r", "pids": [-1], "startedAtMs": 1}),
        json!({"type": "runStarted", "gameId": "g", "runId": "r", "pids": [4294967296u64], "startedAtMs": 1}),
        json!({"type": "runStarted", "gameId": 5, "runId": "r", "pids": [], "startedAtMs": 1}),
        json!({"type": "runStarted", "gameId": "g", "runId": "r", "pids": [], "startedAtMs": 1, "attributes": []}),
        json!({"type": "runEnded", "gameId": "g", "runId": "r", "endedAtMs": "9", "sessionSeconds": 3}),
        json!({"type": "richPresence", "gameId": "g", "runId": "r", "platform": "steam"}),
        json!({"type": "achievementUnlocked", "gameId": "g", "unlockedAtMs": 7}),
        json!({"type": "eventsDropped", "count": -1}),
        json!({"type": "gameChanged"}),
    ];
    for case in cases {
        let kind = case["type"].as_str().unwrap().to_owned();
        assert_eq!(parse(&case), Parsed::Ignored(kind), "{case}");
    }
}

#[test]
fn optional_members_of_the_wrong_type_count_as_absent() {
    let e = event(
        json!({"type": "richPresence", "gameId": "g", "runId": "r", "platform": "steam",
                         "status": 5, "fields": {}}),
    );
    assert!(matches!(e, ServiceEvent::RichPresence { status: None, .. }));
    let e = event(
        json!({"type": "achievementUnlocked", "gameId": "g", "apiName": "A",
                         "displayName": ["x"], "unlockedAtMs": 7, "source": false}),
    );
    assert!(matches!(
        e,
        ServiceEvent::AchievementUnlocked {
            display_name: None,
            source: None,
            ..
        }
    ));
}

#[test]
fn unknown_types_and_stats_updated_are_ignored() {
    let cases = [
        json!({"type": "statsUpdated", "gameId": "g", "platform": "steam", "stats": {}}),
        json!({"type": "somethingLater", "gameId": "g"}),
        json!({"gameId": "g"}),
        json!({"type": 4}),
        json!([1, 2]),
        json!(null),
    ];
    for case in cases {
        assert_eq!(parse(&case), Parsed::Unknown, "{case}");
    }
}

#[test]
fn non_string_field_and_attribute_values_are_skipped() {
    let e = event(
        json!({"type": "richPresence", "gameId": "g", "runId": "r", "platform": "steam",
                         "fields": {"status": "Menu", "score": 5, "nested": {"a": 1}, "nil": null}}),
    );
    assert!(
        matches!(e, ServiceEvent::RichPresence { fields, .. } if fields == map(&[("status", "Menu")]))
    );
    let e = event(
        json!({"type": "runAttributesChanged", "gameId": "g", "runId": "r",
                         "attributes": {"private": true, "mode": "coop"}}),
    );
    assert!(
        matches!(e, ServiceEvent::RunAttributesChanged { attributes, .. } if attributes == map(&[("mode", "coop")]))
    );
}
