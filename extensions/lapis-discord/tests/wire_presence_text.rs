//! `getPresenceText`: Steam token tables in the host language, `null` with retries, other
//! formats ignored.

mod support;

use std::time::Duration;

use serde_json::{json, Value};
use support::engine::{Harness, Reply};
use support::events::{game_json, rich_presence, run_started};
use support::{until, APP, STARTED};

const GAME: &str = "g-hk";
const TITLE: &str = "Hollow Knight";

async fn started(host: Value) -> Harness {
    let mut h = Harness::start(json!({}));
    h.game(GAME, Reply::Result(game_json(GAME, TITLE)));
    h.initialize(host).await;
    h
}

fn steam_table(language: &str, tokens: Value, fallback: Value) -> Value {
    json!({"provider": "lapis-meta-steam", "format": "steam-rich-presence",
           "language": language, "tokens": tokens,
           "fallback": {"language": "en", "tokens": fallback},
           "fetchedAtMs": 1, "maxAgeSeconds": 86400})
}

#[tokio::test(start_paused = true)]
async fn null_uses_the_fallback_text_and_retries_at_15_60_300_seconds() {
    let h = started(json!({ "applicationId": APP })).await;
    h.text(GAME, "en", Reply::Result(Value::Null));
    h.event(run_started(GAME, "r1", &[1], STARTED));
    h.event(rich_presence(
        GAME,
        "r1",
        json!({"steam_display": "#Status_Main"}),
    ));
    h.wait_activity(|a| a["details"] == "In game").await;
    tokio::time::sleep(Duration::from_secs(400)).await;
    let reqs = h.requests("getPresenceText");
    assert_eq!(reqs.len(), 4, "the first request and three retries");
    let gaps: Vec<u64> = reqs
        .windows(2)
        .map(|p| (p[1].at - p[0].at).as_secs())
        .collect();
    assert_eq!(gaps, [15, 60, 300]);
    tokio::time::sleep(Duration::from_secs(1000)).await;
    assert_eq!(h.requests("getPresenceText").len(), 4);
}

#[tokio::test(start_paused = true)]
async fn tokens_resolve_steam_display_in_the_host_language() {
    let h = started(json!({ "applicationId": APP, "language": "de" })).await;
    let table = steam_table(
        "de",
        json!({"#Status_Main": "Im Hauptmenü: {#Mode_%mode%}"}),
        json!({"#Status_Main": "In the main menu", "#Mode_Coop": "Koop"}),
    );
    h.text(GAME, "de", Reply::Result(table));
    h.event(run_started(GAME, "r1", &[1], STARTED));
    let fields = json!({"steam_display": "#Status_Main", "mode": "Coop"});
    h.event(rich_presence(GAME, "r1", fields));
    h.wait_activity(|a| a["details"] == "Im Hauptmenü: Koop")
        .await;
    assert_eq!(h.requests("getPresenceText")[0].params["language"], "de");
    assert_eq!(h.requests("getPresenceText").len(), 1);
}

#[tokio::test(start_paused = true)]
async fn another_format_is_ignored() {
    let h = started(json!({ "applicationId": APP })).await;
    let mut table = steam_table("en", json!({"#Status_Main": "Main"}), json!({}));
    table["format"] = json!("other-format");
    h.text(GAME, "en", Reply::Result(table));
    h.event(run_started(GAME, "r1", &[1], STARTED));
    h.event(rich_presence(
        GAME,
        "r1",
        json!({"steam_display": "#Status_Main"}),
    ));
    h.wait_activity(|a| a["details"] == "In game").await;
    tokio::time::sleep(Duration::from_secs(400)).await;
    assert_eq!(h.requests("getPresenceText").len(), 1);
    assert_eq!(h.last_activity().unwrap()["details"], "In game");
}

#[tokio::test(start_paused = true)]
async fn presence_text_is_requested_in_english_without_a_language() {
    let h = started(json!({ "applicationId": APP })).await;
    let table = steam_table("en", json!({"#Status_Main": "Main menu"}), json!({}));
    h.text(GAME, "en", Reply::Result(table));
    h.event(run_started(GAME, "r1", &[1], STARTED));
    h.event(rich_presence(
        GAME,
        "r1",
        json!({"steam_display": "#Status_Main"}),
    ));
    h.wait_activity(|a| a["details"] == "Main menu").await;
    until(|| !h.requests("getPresenceText").is_empty()).await;
    let req = &h.requests("getPresenceText")[0];
    assert_eq!(req.params, json!({"gameId": GAME, "language": "en"}));
}
