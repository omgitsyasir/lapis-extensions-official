//! Core's `initialize/service*` fixtures (v0.1.0-beta.10) replayed as sent, and the guard that
//! every vendored Service fixture is replayed by one of the `core_fixtures_*` tests.

mod support;

use serde_json::{json, Value};
use support::core_fixture::{event_params, expects, names, sends};
use support::engine::{Harness, Reply};
use support::until;

const GID: &str = "00000000-0000-4000-8000-000000000001";

/// Every Service fixture and the test file that replays it.
const COVERED: &[(&str, &str)] = &[
    ("initialize/service", "core_fixtures_initialize"),
    ("initialize/service-language", "core_fixtures_initialize"),
    (
        "service-events/achievement-unlocked",
        "core_fixtures_events",
    ),
    ("service-events/events-dropped", "core_fixtures_events"),
    ("service-events/game-changed", "core_fixtures_events"),
    (
        "service-events/game-extension-settings-changed",
        "core_fixtures_events",
    ),
    ("service-events/rich-presence", "core_fixtures_events"),
    (
        "service-events/run-attributes-changed",
        "core_fixtures_events",
    ),
    ("service-events/run-ended", "core_fixtures_events"),
    ("service-events/run-pids-changed", "core_fixtures_events"),
    ("service-events/run-started", "core_fixtures_events"),
    ("service-events/stats-updated", "core_fixtures_events"),
    ("service-requests/get-game", "core_fixtures_requests"),
    (
        "service-requests/get-game-not-found",
        "core_fixtures_requests",
    ),
    (
        "service-requests/get-presence-text",
        "core_fixtures_requests",
    ),
    (
        "service-requests/get-presence-text-null",
        "core_fixtures_requests",
    ),
    ("service-requests/no-library", "core_fixtures_requests"),
    ("service-requests/rate-limited", "core_fixtures_requests"),
    ("service-requests/unknown-method", "core_fixtures_requests"),
];

#[test]
fn every_vendored_service_fixture_is_covered() {
    let mut found: Vec<String> = ["initialize/service", "initialize/service-language"]
        .iter()
        .filter(|n| {
            support::core_fixture::dir()
                .join(format!("{n}.json"))
                .is_file()
        })
        .map(|n| n.to_string())
        .collect();
    found.extend(names("service-events"));
    found.extend(names("service-requests"));
    // Any other initialize fixture of the Service kind would be uncovered too.
    for name in names("initialize") {
        let kind = &sends(&name)[0]["params"]["kind"];
        if kind == "Service" {
            assert!(found.contains(&name), "{name} is not covered");
        }
    }
    let want: Vec<&str> = COVERED.iter().map(|(n, _)| *n).collect();
    assert_eq!(found, want);
}

/// Sends one fixture message and waits for the response to its integer id.
async fn exchange(h: &Harness, msg: Value) -> Value {
    let id = msg["id"].as_i64().unwrap();
    h.send(msg);
    let seen = h.seen.clone();
    until(|| seen.lock().unwrap().responses.contains_key(&id)).await;
    let response = seen.lock().unwrap().responses[&id].clone();
    response
}

fn text_requests(h: &Harness) -> Vec<String> {
    h.requests("getPresenceText")
        .iter()
        .map(|r| r.params["language"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test(start_paused = true)]
async fn service_and_service_language_fixtures() {
    // initialize/service: no host params; the sidecar answers its protocol version.
    let h = Harness::start(json!({}));
    let response = exchange(&h, sends("initialize/service")[0].clone()).await;
    assert_eq!(response, expects("initialize/service")[0]);
    assert!(h.serving());

    // initialize/service-language: applicationId and language are taken from hostParams.
    let h = Harness::start(json!({}));
    let mut game = sends("service-requests/get-game")[0]["result"].clone();
    game["settings"] = json!({});
    h.game(GID, Reply::Result(game));
    let text = sends("service-requests/get-presence-text")[0]["result"].clone();
    for language in ["de-DE", "fr"] {
        h.text(GID, language, Reply::Result(text.clone()));
    }
    let messages = sends("initialize/service-language");
    let response = exchange(&h, messages[0].clone()).await;
    assert_eq!(response, expects("initialize/service-language")[0]);
    // "123" is the host's id, too short for Discord: reported, so it was read.
    until(|| {
        h.statuses()
            .last()
            .is_some_and(|s| s["problem"]["code"] == "discord.invalid-setting")
    })
    .await;
    h.event(event_params("service-events/run-started"));
    until(|| text_requests(&h) == ["de-DE"]).await;
    // The trailing hostParamsChanged switches the language without a restart.
    assert_eq!(messages[1]["method"], "hostParamsChanged");
    h.send(messages[1].clone());
    until(|| text_requests(&h) == ["de-DE", "fr"]).await;
    assert!(h.serving());
    assert_eq!(h.requests("getGame").len(), 1);
}
