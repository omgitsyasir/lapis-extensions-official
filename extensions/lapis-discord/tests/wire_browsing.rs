//! The browsing-library presence while the launcher is idle and nothing is played.

mod support;

use std::time::Duration;

use serde_json::{json, Value};
use support::engine::{ready, Harness};
use support::events::{run_ended, run_started};
use support::{APP, STARTED};

const GAME: &str = "g-hk";
const TITLE: &str = "Hollow Knight";

fn browsing(a: &Value) -> bool {
    a["details"] == "Browsing library"
}

#[tokio::test(start_paused = true)]
async fn launcher_idle_with_browsing_on_shows_browsing_library() {
    let mut h = Harness::start(json!({"browsing": true}));
    h.initialize(json!({"applicationId": APP, "launcherIdle": true}))
        .await;
    h.wait_activity(browsing).await;
    assert_eq!(h.fake.activities().last().unwrap().0, APP);
    support::until(|| h.statuses().iter().any(|s| s["showing"] == true)).await;
    // The launcher gets busy: cleared.
    h.notify(
        "hostParamsChanged",
        json!({"hostParams": {"applicationId": APP, "launcherIdle": false}}),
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
async fn browsing_off_launcher_busy_or_no_host_id_shows_nothing() {
    let idle = json!({"applicationId": APP, "launcherIdle": true});
    nothing_for(json!({}), idle.clone()).await;
    nothing_for(json!({"browsing": false}), idle).await;
    nothing_for(json!({"browsing": true}), json!({"applicationId": APP})).await;
    nothing_for(json!({"browsing": true}), json!({"launcherIdle": true})).await;
    let bad_id = json!({"applicationId": "12", "launcherIdle": true});
    nothing_for(json!({"browsing": true}), bad_id).await;
    let off = json!({"browsing": true, "enabled": false});
    nothing_for(off, json!({"applicationId": APP, "launcherIdle": true})).await;
}

#[tokio::test(start_paused = true)]
async fn a_live_run_wins_over_browsing() {
    let host = json!({"applicationId": APP, "launcherIdle": true});
    let h = ready(json!({"browsing": true}), host, GAME, TITLE).await;
    h.wait_activity(browsing).await;
    h.event(run_started(GAME, "r1", &[1], STARTED));
    h.wait_shown(TITLE).await;
    h.event(run_ended(GAME, "r1"));
    h.wait_activity(browsing).await;
}
