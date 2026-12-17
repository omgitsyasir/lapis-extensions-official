//! Core's `service-events/*` fixtures (v0.1.0-beta.10): every event's params parse to the
//! typed event with the fixture's values, and each one drives the service over the wire as the
//! contract says. Adaptations: the host's `applicationId` arrives in a `hostParamsChanged`
//! after `initialize/service` (which has none), the `getGame` answer is core's `get-game`
//! result with empty `settings`, and a `runAttributesChanged` with no attributes (not a
//! fixture) makes the run public, since the fixtures' runs are private.

mod support;

use std::collections::BTreeMap;
use std::time::Duration;

use lapis_discord::contract::events::{parse, Parsed, ServiceEvent};
use serde_json::{json, Value};
use support::core_fixture::{event_params, expects, names, sends};
use support::engine::{Harness, Reply};
use support::{until, APP};

const GID: &str = "00000000-0000-4000-8000-000000000001";
const RID: &str = "00000000-0000-4000-8000-0000000000a1";
const TITLE: &str = "Example Quest";
/// One second after the fixtures' achievement, five minutes into their run.
const CLOCK: u64 = 1_766_000_301_000;

fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

fn fixture_event(name: &str) -> Value {
    event_params(&format!("service-events/{name}"))
}

fn parsed(name: &str) -> ServiceEvent {
    match parse(&fixture_event(name)) {
        Parsed::Event(e) => e,
        other => panic!("{name}: {other:?}"),
    }
}

#[test]
fn every_service_event_fixture_parses() {
    let (g, r) = (GID.to_owned(), RID.to_owned());
    let want = [
        (
            "achievement-unlocked",
            ServiceEvent::AchievementUnlocked {
                game_id: g.clone(),
                api_name: "ACH_FIRST_CAVE".into(),
                display_name: Some("First cave".into()),
                unlocked_at_ms: 1_766_000_300_000,
                source: Some("game".into()),
            },
        ),
        ("events-dropped", ServiceEvent::EventsDropped { count: 37 }),
        (
            "game-changed",
            ServiceEvent::GameChanged { game_id: g.clone() },
        ),
        (
            "game-extension-settings-changed",
            ServiceEvent::GameExtensionSettingsChanged { game_id: g.clone() },
        ),
        (
            "rich-presence",
            ServiceEvent::RichPresence {
                game_id: g.clone(),
                run_id: r.clone(),
                platform: Some("example".into()),
                status: Some("Exploring".into()),
                fields: map(&[("level", "3"), ("area", "caves")]),
            },
        ),
        (
            "run-attributes-changed",
            ServiceEvent::RunAttributesChanged {
                game_id: g.clone(),
                run_id: r.clone(),
                attributes: map(&[("private", "true"), ("mode", "coop")]),
            },
        ),
        (
            "run-ended",
            ServiceEvent::RunEnded {
                game_id: g.clone(),
                run_id: r.clone(),
                ended_at_ms: Some(1_766_000_900_000),
                session_seconds: Some(900),
            },
        ),
        (
            "run-pids-changed",
            ServiceEvent::RunPidsChanged {
                game_id: g.clone(),
                run_id: r.clone(),
                pids: vec![4120, 4188, 4192],
            },
        ),
        (
            "run-started",
            ServiceEvent::RunStarted {
                game_id: g,
                run_id: r,
                pids: vec![4120],
                started_at_ms: 1_766_000_000_000,
                attributes: map(&[("private", "true")]),
            },
        ),
    ];
    for (name, event) in want {
        assert_eq!(parsed(name), event, "{name}");
    }
    // statsUpdated is delivered to services that list it; this one does not use it.
    assert_eq!(parse(&fixture_event("stats-updated")), Parsed::Unknown);
    // Every fixture is a notification `event` and every one is checked above.
    let all = names("service-events");
    assert_eq!(all.len(), 10);
    for name in all {
        let send = &sends(&name)[0];
        assert_eq!(send["method"], "event", "{name}");
        assert!(send.get("id").is_none(), "{name}");
    }
}

/// `initialize/service` as sent, then the host's application id; `getGame` answers core's
/// result and `getPresenceText` core's (another format: no tokens, never asked again).
async fn started(config: Value) -> Harness {
    let h = Harness::start_at(config, CLOCK);
    let mut game = sends("service-requests/get-game")[0]["result"].clone();
    game["settings"] = json!({});
    h.game(GID, Reply::Result(game));
    let text = sends("service-requests/get-presence-text")[0]["result"].clone();
    h.text(GID, "en", Reply::Result(text));
    h.send(sends("initialize/service")[0].clone());
    let seen = h.seen.clone();
    until(|| seen.lock().unwrap().responses.contains_key(&1)).await;
    let response = h.seen.lock().unwrap().responses[&1].clone();
    assert_eq!(response, expects("initialize/service")[0]);
    h.notify(
        "hostParamsChanged",
        json!({"hostParams": {"applicationId": APP}}),
    );
    h
}

fn public() -> Value {
    json!({"type": "runAttributesChanged", "gameId": GID, "runId": RID, "attributes": {}})
}

fn never_shown(h: &Harness) -> bool {
    h.activities().iter().all(|a| a["name"] != TITLE)
}

#[tokio::test(start_paused = true)]
async fn each_service_event_fixture_drives_the_service() {
    let config = json!({"hideUnfocused": true, "achievementFlashSeconds": 600});
    let h = started(config).await;
    h.probe.set(Some(4188), Some(0));
    // runStarted: the game is read; the run is private (and 4188 is not its process yet).
    h.event(fixture_event("run-started"));
    until(|| h.requests("getGame").len() == 1).await;
    assert_eq!(h.requests("getGame")[0].params, json!({"gameId": GID}));
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert!(never_shown(&h));
    h.event(public());
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert!(never_shown(&h), "4188 is not one of the run's pids yet");
    // runPidsChanged: 4188 is now the run's, so it is in front.
    h.event(fixture_event("run-pids-changed"));
    h.wait_shown(TITLE).await;
    assert_eq!(
        h.last_activity().unwrap()["timestamps"]["start"],
        1_766_000_000u64
    );
    // richPresence: the status reaches the activity.
    h.event(fixture_event("rich-presence"));
    h.wait_activity(|a| a["details"] == "Exploring").await;
    // statsUpdated: ignored silently.
    h.event(fixture_event("stats-updated"));
    // achievementUnlocked: the display name flashes.
    h.event(fixture_event("achievement-unlocked"));
    h.wait_activity(|a| {
        a["state"]
            .as_str()
            .is_some_and(|s| s.contains("First cave"))
    })
    .await;
    // runAttributesChanged: private again, so hidden.
    h.event(fixture_event("run-attributes-changed"));
    h.wait_cleared().await;
    h.event(public());
    h.wait_shown(TITLE).await;
    // runEnded: cleared, the run is gone.
    h.event(fixture_event("run-ended"));
    h.wait_cleared().await;
    h.event(public());
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert!(h.last_activity().unwrap().is_null());
    let logs = h.logs();
    assert!(!logs.iter().any(|l| l.contains("ignored a")), "{logs:?}");
}

#[tokio::test(start_paused = true)]
async fn events_dropped_fixture_rereads_live_games() {
    let h = started(json!({})).await;
    h.event(fixture_event("run-started"));
    h.event(public());
    h.wait_shown(TITLE).await;
    until(|| h.requests("getPresenceText").len() == 1).await;
    h.event(fixture_event("events-dropped"));
    until(|| h.requests("getGame").len() == 2).await;
    until(|| h.requests("getPresenceText").len() == 2).await;
    let logs = h.logs();
    let dropped = logs.iter().filter(|l| l.contains("dropped 37 events"));
    assert_eq!(dropped.count(), 1, "{logs:?}");
    assert_eq!(h.last_activity().unwrap()["name"], TITLE);
}

#[tokio::test(start_paused = true)]
async fn game_changed_fixture_refetches_game_and_presence_text() {
    let h = started(json!({})).await;
    h.event(fixture_event("run-started"));
    h.event(public());
    h.wait_shown(TITLE).await;
    until(|| h.requests("getPresenceText").len() == 1).await;
    // The extension's own settings changed: the game (with its settings) only.
    h.event(fixture_event("game-extension-settings-changed"));
    until(|| h.requests("getGame").len() == 2).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(h.requests("getPresenceText").len(), 1);
    // The game record changed: the game and its presence text.
    h.event(fixture_event("game-changed"));
    until(|| h.requests("getGame").len() == 3).await;
    until(|| h.requests("getPresenceText").len() == 2).await;
    let text = &h.requests("getPresenceText")[1];
    assert_eq!(text.params, json!({"gameId": GID, "language": "en"}));
}
