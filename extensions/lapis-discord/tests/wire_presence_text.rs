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

#[tokio::test(start_paused = true)]
async fn text_is_fetched_again_after_game_changed() {
    let h = started(json!({ "applicationId": APP })).await;
    let table = steam_table("en", json!({"#Status_Main": "Main menu"}), json!({}));
    h.text(GAME, "en", Reply::Result(table));
    h.event(run_started(GAME, "r1", &[1], STARTED));
    let fields = json!({"steam_display": "#Status_Main"});
    h.event(rich_presence(GAME, "r1", fields));
    h.wait_activity(|a| a["details"] == "Main menu").await;
    // A settings change reads the game only; a game change reads the text too.
    h.event(json!({"type": "gameExtensionSettingsChanged", "gameId": GAME}));
    until(|| h.requests("getGame").len() == 2).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(h.requests("getPresenceText").len(), 1);
    let table = steam_table("en", json!({"#Status_Main": "Title screen"}), json!({}));
    h.text(GAME, "en", Reply::Result(table));
    h.event(json!({"type": "gameChanged", "gameId": GAME}));
    until(|| h.requests("getPresenceText").len() == 2).await;
    h.wait_activity(|a| a["details"] == "Title screen").await;
    assert_eq!(h.requests("getGame").len(), 3);
}

#[tokio::test(start_paused = true)]
async fn old_table_stays_until_the_refetch_answers() {
    let h = started(json!({ "applicationId": APP })).await;
    let table = steam_table("en", json!({"#Status_Main": "Main menu"}), json!({}));
    h.text(GAME, "en", Reply::Result(table));
    h.event(run_started(GAME, "r1", &[1], STARTED));
    let fields = json!({"steam_display": "#Status_Main"});
    h.event(rich_presence(GAME, "r1", fields));
    h.wait_activity(|a| a["details"] == "Main menu").await;
    // The refetch is not answered, then answered null (a failed refetch): the old table stays.
    let before = h.activities().len();
    h.text(GAME, "en", Reply::Silent);
    h.event(json!({"type": "gameChanged", "gameId": GAME}));
    until(|| h.requests("getPresenceText").len() == 2).await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!(h.last_activity().unwrap()["details"], "Main menu");
    h.text(GAME, "en", Reply::Result(Value::Null));
    tokio::time::sleep(Duration::from_secs(30)).await;
    assert!(
        h.requests("getPresenceText").len() >= 3,
        "retried after the timeout"
    );
    let since = h.activities().split_off(before);
    assert!(
        since.iter().all(|a| a["details"] == "Main menu"),
        "{since:?}"
    );
    // The next answer with a table replaces it.
    let table = steam_table("en", json!({"#Status_Main": "Title screen"}), json!({}));
    h.text(GAME, "en", Reply::Result(table));
    h.wait_activity(|a| a["details"] == "Title screen").await;
}
