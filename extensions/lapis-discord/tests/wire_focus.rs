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

#[tokio::test(start_paused = true)]
async fn first_update_waits_for_the_first_probe_reading() {
    let h = ready(json!({"hideUnfocused": true}), host(), GAME, TITLE).await;
    // The game is not in front: the presence must never be shown, not even briefly.
    h.probe.set(Some(999), Some(0));
    h.event(run_started(GAME, "r1", &[100], STARTED));
    until(|| h.probe.reads() > 0).await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert!(
        h.activities().iter().all(|a| a["name"] != TITLE),
        "{:?}",
        h.activities()
    );
    assert!(h.statuses().iter().all(|s| s["showing"] != true));
    h.probe.set(Some(100), Some(0));
    h.wait_shown(TITLE).await;
}

/// Lets the runtime's tasks run, waiting at most 5 s of real time for `cond`. Paused time
/// does not auto-advance while a blocking read runs, so tests drive the clock by hand.
async fn settle(mut cond: impl FnMut() -> bool) {
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while !cond() {
        assert!(std::time::Instant::now() < deadline, "never settled");
        tokio::task::yield_now().await;
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// The read hangs; the hold must end at the probe timeout (1 s) and not before.
#[tokio::test(start_paused = true)]
async fn a_probe_timeout_releases_the_hold_within_one_second() {
    let h = ready(json!({"hideUnfocused": true}), host(), GAME, TITLE).await;
    // A late real reading would hide the presence (another window is in front): only the
    // probe timeout, which counts as unknown, can show it.
    h.probe.set(Some(999), Some(0));
    h.probe
        .hang
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let _release = Release(h.probe.clone());
    h.event(run_started(GAME, "r1", &[100], STARTED));
    // The read has started, so its timeout is armed at the paused clock's 0.
    settle(|| h.probe.reads() > 0).await;
    tokio::time::advance(Duration::from_millis(900)).await;
    for _ in 0..50 {
        tokio::task::yield_now().await;
    }
    assert!(h.activities().is_empty(), "{:?}", h.activities());
    // Past the timeout the read counts as unknown, which never hides.
    tokio::time::advance(Duration::from_millis(200)).await;
    settle(|| h.last_activity().is_some_and(|a| a["name"] == TITLE)).await;
}

/// Ends the probe's hang when the test ends, also when an assertion failed.
struct Release(support::FakeProbe);

impl Drop for Release {
    fn drop(&mut self) {
        self.0.release();
    }
}
