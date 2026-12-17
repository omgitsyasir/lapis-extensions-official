//! The wire: initialize, unknown methods and notifications, host params, shutdown and EOF.

mod support;

use serde_json::{json, Value};
use support::engine::{ready, Harness, Reply};
use support::events::{game_with_settings, rich_presence, run_started};
use support::{until, APP, APP2, STARTED};

const GAME: &str = "g-hk";
const TITLE: &str = "Hollow Knight";

#[tokio::test(start_paused = true)]
async fn initialize_answers_protocol_version_one() {
    let mut h = Harness::start(json!({}));
    let first = h.initialize(json!({})).await;
    assert_eq!(first["result"], json!({"protocolVersion": 1}));
    // Another version is answered with 1 as well: the engine refuses the mismatch.
    let params = json!({"protocolVersion": 2, "kind": "Service", "hostParams": {}});
    let again = h.request("initialize", params).await;
    assert_eq!(again["result"], json!({"protocolVersion": 1}));
    assert!(h.serving());
}

#[tokio::test(start_paused = true)]
async fn initialize_without_host_params_uses_defaults_and_english() {
    let mut h = Harness::start(json!({}));
    h.game(GAME, Reply::Result(support::events::game_json(GAME, TITLE)));
    let params =
        json!({"protocolVersion": 1, "kind": "Service", "deviceId": "d", "engineVersion": "x"});
    let response = h.request("initialize", params).await;
    assert_eq!(response["result"]["protocolVersion"], 1);
    h.event(run_started(GAME, "r1", &[100], STARTED));
    until(|| !h.requests("getPresenceText").is_empty()).await;
    let text = &h.requests("getPresenceText")[0];
    assert_eq!(text.params, json!({"gameId": GAME, "language": "en"}));
    // No application id from the host and none for the game: nothing is shown.
    until(|| {
        h.statuses()
            .iter()
            .any(|s| s["problem"]["code"] == "discord.application-id-missing")
    })
    .await;
    assert!(h.activities().is_empty());
}

#[tokio::test(start_paused = true)]
async fn unknown_method_answers_method_not_found() {
    let mut h = Harness::start(json!({}));
    let before = h.request("compact", json!({})).await;
    assert_eq!(before["error"]["code"], -32601);
    h.initialize(json!({})).await;
    for method in ["configure", "x.debug", "shutdown"] {
        let response = h.request(method, json!({})).await;
        assert_eq!(response["error"]["code"], -32601, "{method}");
        assert!(response["error"].get("data").is_none());
    }
    assert!(h.serving());
}

#[tokio::test(start_paused = true)]
async fn unknown_notifications_cancel_and_garbage_lines_are_ignored() {
    let mut h = Harness::start(json!({}));
    h.initialize(json!({"applicationId": APP})).await;
    h.send_raw("this is not json");
    h.send_raw("[1, 2, 3]");
    h.send_raw("");
    h.notify("$/cancel", json!({"id": 7}));
    h.notify("somethingNew", json!({"a": 1}));
    h.send(json!({"jsonrpc": "2.0"}));
    let status = h.request("status", json!({})).await;
    assert_eq!(status["result"]["discord"], "disconnected");
    assert!(h.serving());
    let logs = h.logs();
    assert!(logs.iter().any(|l| l.contains("not a JSON-RPC object")));
}

#[tokio::test(start_paused = true)]
async fn host_params_changed_switches_the_application_id_without_a_restart() {
    let h = ready(json!({}), json!({"applicationId": APP}), GAME, TITLE).await;
    h.event(run_started(GAME, "r1", &[100], STARTED));
    h.wait_shown(TITLE).await;
    assert_eq!(h.fake.activities().last().unwrap().0, APP);
    h.notify(
        "hostParamsChanged",
        json!({"hostParams": {"applicationId": APP2}}),
    );
    until(|| {
        h.fake
            .activities()
            .last()
            .is_some_and(|(app, _)| app == APP2)
    })
    .await;
    assert_eq!(h.fake.activities().last().unwrap().1["name"], TITLE);
    assert!(h.serving());
    assert_eq!(h.requests("getGame").len(), 1, "no restart, no refetch");
}

#[tokio::test(start_paused = true)]
async fn host_params_changed_language_refetches_presence_text() {
    let h = ready(json!({}), json!({"applicationId": APP}), GAME, TITLE).await;
    h.event(run_started(GAME, "r1", &[100], STARTED));
    until(|| h.requests("getPresenceText").len() == 1).await;
    let params = json!({"hostParams": {"applicationId": APP, "language": "de"}});
    h.notify("hostParamsChanged", params);
    until(|| h.requests("getPresenceText").len() == 2).await;
    assert_eq!(h.requests("getPresenceText")[1].params["language"], "de");
}

#[tokio::test(start_paused = true)]
async fn shutdown_clears_the_activity_and_returns() {
    let mut h = ready(json!({}), json!({"applicationId": APP}), GAME, TITLE).await;
    h.event(run_started(GAME, "r1", &[100], STARTED));
    h.wait_shown(TITLE).await;
    h.shutdown().await.unwrap();
    assert_eq!(h.last_activity(), Some(Value::Null));
}

#[tokio::test(start_paused = true)]
async fn end_of_input_clears_the_activity_and_returns() {
    let mut h = ready(json!({}), json!({"applicationId": APP}), GAME, TITLE).await;
    h.event(run_started(GAME, "r1", &[100], STARTED));
    h.wait_shown(TITLE).await;
    h.close_input();
    h.finished().await.unwrap();
    assert_eq!(h.last_activity(), Some(Value::Null));
}

#[tokio::test(start_paused = true)]
async fn host_params_settings_and_titles_are_never_logged() {
    let secret_title = "Secret Title Zeta";
    let line2 = json!({"preset": "custom", "template": "Secret line {title}"});
    let settings = json!({"line2": line2, "fallbackText": "Secret fallback"});
    let line1 = json!({"preset": "custom", "template": "Secret config line"});
    let mut h = Harness::start(json!({ "line1": line1 }));
    h.game(
        GAME,
        Reply::Result(game_with_settings(GAME, secret_title, settings)),
    );
    h.game("g-err", Reply::Error(-32000, Some("game.broken")));
    h.initialize(json!({"applicationId": APP, "language": "xx-Secret"}))
        .await;
    h.event(run_started(GAME, "r1", &[100], STARTED));
    h.event(rich_presence(
        GAME,
        "r1",
        json!({"status": "Secret status"}),
    ));
    h.event(run_started("g-err", "r2", &[101], STARTED - 1));
    h.event(json!({"type": "runStarted", "gameId": "Secret id field"}));
    h.event(json!({"type": "eventsDropped", "count": 3}));
    h.send(json!({"jsonrpc": "2.0", "id": "d999", "result": {"title": secret_title}}));
    h.wait_activity(|a| {
        a["state"]
            .as_str()
            .is_some_and(|s| s.contains("Secret line"))
    })
    .await;
    h.notify(
        "hostParamsChanged",
        json!({"hostParams": {"applicationId": APP2}}),
    );
    h.shutdown().await.unwrap();
    let logs = h.logs();
    assert!(!logs.is_empty());
    for line in logs {
        for secret in ["Secret", APP, APP2, "https://", "Steam"] {
            assert!(!line.contains(secret), "{line:?} leaks {secret}");
        }
    }
}
