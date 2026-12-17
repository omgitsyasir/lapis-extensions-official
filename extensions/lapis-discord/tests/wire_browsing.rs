//! The browsing-library presence while the launcher window is shown, nothing is played and
//! the user is not idle.

mod support;

use std::time::Duration;

use serde_json::{json, Value};
use support::engine::{ready, Harness};
use support::events::{run_ended, run_started};
use support::{until, APP, STARTED};

const GAME: &str = "g-hk";
const TITLE: &str = "Hollow Knight";

fn browsing(a: &Value) -> bool {
    a["details"] == "Browsing library"
}

fn visible() -> Value {
    json!({"applicationId": APP, "launcherVisible": true})
}

#[tokio::test(start_paused = true)]
async fn launcher_visible_with_browsing_on_shows_browsing_library() {
    let mut h = Harness::start(json!({"browsing": true}));
    h.initialize(visible()).await;
    h.wait_activity(browsing).await;
    assert_eq!(h.fake.activities().last().unwrap().0, APP);
    until(|| h.statuses().iter().any(|s| s["showing"] == true)).await;
    // The launcher window is hidden: cleared.
    h.notify(
        "hostParamsChanged",
        json!({"hostParams": {"applicationId": APP, "launcherVisible": false}}),
    );
    h.wait_cleared().await;
}

async fn nothing_for(config: Value, host: Value) {
    let mut h = Harness::start(config);
    h.initialize(host).await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert!(h.activities().is_empty());
    let status = h.request("status", json!({})).await;
    assert_eq!(status["result"]["showing"], false);
}

#[tokio::test(start_paused = true)]
async fn browsing_off_launcher_hidden_or_no_host_id_shows_nothing() {
    nothing_for(json!({}), visible()).await;
    nothing_for(json!({"browsing": false}), visible()).await;
    let on = || json!({"browsing": true});
    nothing_for(on(), json!({"applicationId": APP})).await;
    let hidden = json!({"applicationId": APP, "launcherVisible": false});
    nothing_for(on(), hidden).await;
    // The old param is not read.
    let old = json!({"applicationId": APP, "launcherIdle": true});
    nothing_for(on(), old).await;
    nothing_for(on(), json!({"launcherVisible": true})).await;
    let bad_id = json!({"applicationId": "12", "launcherVisible": true});
    nothing_for(on(), bad_id).await;
    nothing_for(json!({"browsing": true, "enabled": false}), visible()).await;
}

#[tokio::test(start_paused = true)]
async fn a_live_run_wins_over_browsing() {
    let h = ready(json!({"browsing": true}), visible(), GAME, TITLE).await;
    h.wait_activity(browsing).await;
    h.event(run_started(GAME, "r1", &[1], STARTED));
    h.wait_shown(TITLE).await;
    h.event(run_ended(GAME, "r1"));
    h.wait_activity(browsing).await;
}

#[tokio::test(start_paused = true)]
async fn input_idle_past_the_minutes_hides_browsing_and_input_shows_again() {
    let config = json!({"browsing": true, "idleHideMinutes": 5});
    let mut h = Harness::start(config);
    h.probe.set(None, Some(60));
    h.initialize(visible()).await;
    h.wait_activity(browsing).await;
    h.probe.set(None, Some(300));
    h.wait_cleared().await;
    h.probe.set(None, Some(1));
    h.wait_activity(browsing).await;
}

#[tokio::test(start_paused = true)]
async fn unknown_input_idle_never_hides_browsing() {
    let mut h = Harness::start(json!({"browsing": true, "idleHideMinutes": 1}));
    h.probe.set(None, None);
    h.initialize(visible()).await;
    h.wait_activity(browsing).await;
    tokio::time::sleep(Duration::from_secs(10)).await;
    assert!(h.probe.reads() >= 4, "{} reads", h.probe.reads());
    assert!(browsing(&h.last_activity().unwrap()));
}

#[tokio::test(start_paused = true)]
async fn idle_probe_is_polled_for_browsing_only_when_it_could_show() {
    // No idle setting: browsing shows without polling.
    let mut h = Harness::start(json!({"browsing": true}));
    h.initialize(visible()).await;
    h.wait_activity(browsing).await;
    tokio::time::sleep(Duration::from_secs(20)).await;
    assert_eq!(h.probe.reads(), 0);

    // The setting is set but the launcher window is hidden: nothing shown, no polling.
    let mut h = Harness::start(json!({"browsing": true, "idleHideMinutes": 5}));
    h.initialize(json!({"applicationId": APP, "launcherVisible": false}))
        .await;
    tokio::time::sleep(Duration::from_secs(20)).await;
    assert_eq!(h.probe.reads(), 0);
    assert!(h.activities().is_empty());
    h.notify("hostParamsChanged", json!({"hostParams": visible()}));
    h.wait_activity(browsing).await;
    until(|| h.probe.reads() > 0).await;
}
