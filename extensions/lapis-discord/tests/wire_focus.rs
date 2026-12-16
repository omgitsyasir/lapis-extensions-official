//! Focus and idle over the wire, with the fake probe in paused time.

mod support;

use std::time::Duration;

use serde_json::json;
use support::engine::ready;
use support::events::run_started;
use support::{until, APP, STARTED};

const GAME: &str = "g-hk";
const TITLE: &str = "Hollow Knight";

fn host() -> serde_json::Value {
    json!({ "applicationId": APP })
}

#[tokio::test(start_paused = true)]
async fn foreground_elsewhere_hides_when_hide_unfocused_is_on_and_shows_again() {
    let h = ready(json!({"hideUnfocused": true}), host(), GAME, TITLE).await;
    h.probe.set(Some(100), Some(0));
    h.event(run_started(GAME, "r1", &[100, 101], STARTED));
    h.wait_shown(TITLE).await;
    h.probe.set(Some(999), Some(0));
    h.wait_cleared().await;
    h.probe.set(Some(101), Some(0));
    h.wait_shown(TITLE).await;
}

#[tokio::test(start_paused = true)]
async fn unknown_foreground_or_no_pids_never_hides() {
    let h = ready(json!({"hideUnfocused": true}), host(), GAME, TITLE).await;
    h.probe.set(None, None);
    h.event(run_started(GAME, "r1", &[100], STARTED));
    h.wait_shown(TITLE).await;
    tokio::time::sleep(Duration::from_secs(10)).await;
    assert!(h.probe.reads() >= 4);
    assert_eq!(h.last_activity().unwrap()["name"], TITLE);
    // A run without pids (a store-launched game) is unknown too.
    h.event(support::events::run_ended(GAME, "r1"));
    h.wait_cleared().await;
    h.probe.set(Some(999), Some(0));
    h.event(run_started(GAME, "r2", &[], STARTED));
    h.wait_shown(TITLE).await;
    tokio::time::sleep(Duration::from_secs(10)).await;
    assert_eq!(h.last_activity().unwrap()["name"], TITLE);
}

#[tokio::test(start_paused = true)]
async fn idle_past_the_minutes_hides_and_input_shows_again() {
    let h = ready(json!({"idleHideMinutes": 5}), host(), GAME, TITLE).await;
    h.probe.set(None, Some(60));
    h.event(run_started(GAME, "r1", &[100], STARTED));
    h.wait_shown(TITLE).await;
    h.probe.set(None, Some(300));
    h.wait_cleared().await;
    h.probe.set(None, Some(1));
    h.wait_shown(TITLE).await;
    // Unknown idle time never hides.
    h.probe.set(None, None);
    tokio::time::sleep(Duration::from_secs(10)).await;
    assert_eq!(h.last_activity().unwrap()["name"], TITLE);
}

#[tokio::test(start_paused = true)]
async fn probe_is_polled_only_when_a_setting_needs_it() {
    let h = ready(json!({}), host(), GAME, TITLE).await;
    h.event(run_started(GAME, "r1", &[100], STARTED));
    h.wait_shown(TITLE).await;
    tokio::time::sleep(Duration::from_secs(30)).await;
    assert_eq!(h.probe.reads(), 0);

    let h = ready(json!({"hideUnfocused": true}), host(), GAME, TITLE).await;
    h.event(run_started(GAME, "r1", &[100], STARTED));
    h.wait_shown(TITLE).await;
    until(|| h.probe.reads() > 0).await;
    let before = h.probe.reads();
    tokio::time::sleep(Duration::from_secs(20)).await;
    let polls = h.probe.reads() - before;
    assert!((9..=11).contains(&polls), "{polls} reads in 20 s");
    // No run selected: no polling.
    h.event(support::events::run_ended(GAME, "r1"));
    h.wait_cleared().await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    let after = h.probe.reads();
    tokio::time::sleep(Duration::from_secs(20)).await;
    assert_eq!(h.probe.reads(), after);
}
