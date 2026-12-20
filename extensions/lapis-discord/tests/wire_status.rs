//! `status` and `statusChanged`: `{discord, detected, showing, problem?}`.

mod support;

use serde_json::json;
use support::engine::{ready, Harness, Reply};
use support::events::run_started;
use support::{until, APP, STARTED};

const GAME: &str = "g-hk";
const TITLE: &str = "Hollow Knight";

#[tokio::test(start_paused = true)]
async fn status_reports_link_showing_and_no_problem() {
    let mut h = Harness::start(json!({}));
    let before = h.request("status", json!({})).await;
    assert_eq!(
        before["result"],
        json!({"discord": "disconnected", "detected": false, "showing": false})
    );
    h.game(GAME, Reply::Result(support::events::game_json(GAME, TITLE)));
    h.initialize(json!({ "applicationId": APP })).await;
    h.event(run_started(GAME, "r1", &[1], STARTED));
    h.wait_shown(TITLE).await;
    until(|| h.statuses().last().is_some_and(|s| s["showing"] == true)).await;
    let status = h.request("status", json!({})).await;
    assert_eq!(
        status["result"],
        json!({"discord": "connected", "detected": true, "showing": true})
    );
    assert_eq!(h.statuses().last().unwrap(), &status["result"]);
    // Discord quits: still wanted, but not showing.
    h.fake.crash();
    until(|| {
        h.statuses()
            .last()
            .is_some_and(|s| s["discord"] == "disconnected" && s["showing"] == false)
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn detected_is_true_while_disconnected_when_local_discord_is_present() {
    let mut h = Harness::start(json!({}));
    h.fake.set_detected(true);

    let before = h.request("status", json!({})).await;
    assert_eq!(
        before["result"],
        json!({"discord": "disconnected", "detected": true, "showing": false})
    );

    h.initialize(json!({ "applicationId": APP })).await;
    until(|| !h.statuses().is_empty()).await;
    let after = h.request("status", json!({})).await;
    assert_eq!(
        after["result"],
        json!({"discord": "disconnected", "detected": true, "showing": false})
    );
    assert_eq!(h.statuses().last().unwrap(), &after["result"]);
}

#[tokio::test(start_paused = true)]
async fn missing_application_id_sends_status_changed_with_the_problem() {
    let h = ready(json!({}), json!({}), GAME, TITLE).await;
    h.event(run_started(GAME, "r1", &[1], STARTED));
    until(|| !h.statuses().is_empty()).await;
    let last = h.statuses().last().unwrap().clone();
    assert_eq!(last["problem"]["code"], "discord.application-id-missing");
    assert!(last["problem"]["message"].is_string());
    assert_eq!(last["showing"], false);
    // A host id fixes it: the problem is gone from the next status.
    h.notify(
        "hostParamsChanged",
        json!({"hostParams": {"applicationId": APP}}),
    );
    until(|| {
        h.statuses()
            .last()
            .is_some_and(|s| s["showing"] == true && s.get("problem").is_none())
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn invalid_host_application_id_is_an_invalid_setting_problem() {
    let mut h = Harness::start(json!({}));
    h.initialize(json!({"applicationId": "12345"})).await;
    until(|| !h.statuses().is_empty()).await;
    let status = h.request("status", json!({})).await;
    assert_eq!(
        status["result"]["problem"]["code"],
        "discord.invalid-setting"
    );
    let message = status["result"]["problem"]["message"].as_str().unwrap();
    assert!(!message.contains("12345"));
}

#[tokio::test(start_paused = true)]
async fn rejected_activity_is_reported_as_a_problem_and_not_showing() {
    let mut h = Harness::start(json!({}));
    h.fake.set_detected(true);
    h.fake.world.lock().unwrap().reject = true;
    h.game(GAME, Reply::Result(support::events::game_json(GAME, TITLE)));
    h.initialize(json!({ "applicationId": APP })).await;
    h.event(run_started(GAME, "r1", &[1], STARTED));
    until(|| !h.fake.activities().is_empty()).await;
    until(|| {
        h.statuses().last().is_some_and(|s| {
            s["showing"] == false
                && s["discord"] == "connected"
                && s["problem"]["code"] == "discord.rejected"
        })
    })
    .await;
    let status = h.request("status", json!({})).await;
    assert_eq!(status["result"]["problem"]["code"], "discord.rejected");
    assert!(status["result"]["problem"]["message"].is_string());
    assert_eq!(status["result"]["showing"], false);

    // A new activity that Discord accepts clears the problem and shows again.
    h.fake.world.lock().unwrap().reject = false;
    h.event(run_started(GAME, "r2", &[1], STARTED + 30_000));
    until(|| {
        h.statuses()
            .last()
            .is_some_and(|s| s["showing"] == true && s.get("problem").is_none())
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn library_missing_outranks_other_problems() {
    let mut h = Harness::start(json!({}));
    h.game(GAME, Reply::Error(-32601, None));
    h.initialize(json!({"applicationId": "12345"})).await;
    h.event(run_started(GAME, "r1", &[1], STARTED));
    until(|| {
        h.statuses()
            .last()
            .is_some_and(|s| s["problem"]["code"] == "discord.library-missing")
    })
    .await;
    let codes: Vec<_> = h
        .statuses()
        .iter()
        .map(|s| s["problem"]["code"].clone())
        .collect();
    assert_eq!(codes[0], "discord.invalid-setting");
}
