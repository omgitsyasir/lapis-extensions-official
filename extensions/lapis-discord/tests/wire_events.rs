//! Run events over the wire, against the fake engine and the fake Discord.

mod support;

use serde_json::{json, Value};
use support::engine::{ready, Reply};
use support::events::{
    game_json, game_with_settings, pids_changed, rich_presence, run_ended, run_started,
};
use support::{until, APP, STARTED};

const GAME: &str = "g-hk";
const TITLE: &str = "Hollow Knight";

fn host() -> Value {
    json!({ "applicationId": APP })
}

#[tokio::test(start_paused = true)]
async fn run_started_fetches_the_game_then_presence_text_and_shows_the_activity() {
    let h = ready(json!({}), host(), GAME, TITLE).await;
    h.event(run_started(GAME, "r1", &[100], STARTED));
    h.wait_shown(TITLE).await;
    until(|| !h.requests("getPresenceText").is_empty()).await;
    let games = h.requests("getGame");
    let texts = h.requests("getPresenceText");
    assert_eq!(games.len(), 1);
    assert_eq!(games[0].params, json!({ "gameId": GAME }));
    assert!(games[0].at <= texts[0].at);
    let seen = h.seen.lock().unwrap();
    let order: Vec<&str> = seen.requests.iter().map(|r| r.method.as_str()).collect();
    assert_eq!(order, ["getGame", "getPresenceText"]);
    drop(seen);
    let activity = h.last_activity().unwrap();
    assert_eq!(activity["timestamps"]["start"], STARTED / 1000);
    assert_eq!(
        activity["assets"]["large_image"],
        "https://cdn.example.com/hk/cover.jpg"
    );
    assert_eq!(
        activity["buttons"][0]["url"],
        "https://store.steampowered.com/app/367520"
    );
}

#[tokio::test(start_paused = true)]
async fn run_ended_clears_the_activity() {
    let h = ready(json!({}), host(), GAME, TITLE).await;
    h.event(run_started(GAME, "r1", &[100], STARTED));
    h.wait_shown(TITLE).await;
    h.event(run_ended(GAME, "r1"));
    h.wait_cleared().await;
}

#[tokio::test(start_paused = true)]
async fn run_pids_changed_replaces_the_pid_set() {
    let h = ready(json!({"hideUnfocused": true}), host(), GAME, TITLE).await;
    h.probe.set(Some(200), Some(0));
    h.event(run_started(GAME, "r1", &[100], STARTED));
    // The foreground process is not the run's: hidden once the probe was read (until then
    // focus is unknown, which never hides).
    until(|| h.probe.reads() > 0).await;
    until(|| h.last_activity().is_none_or(|a| a.is_null())).await;
    h.event(pids_changed(GAME, "r1", &[100, 200]));
    h.wait_shown(TITLE).await;
    h.event(pids_changed(GAME, "r1", &[300]));
    h.wait_cleared().await;
}

#[tokio::test(start_paused = true)]
async fn private_true_turns_the_presence_off_and_other_values_do_not() {
    let h = ready(json!({}), host(), GAME, TITLE).await;
    h.event(run_started(GAME, "r1", &[100], STARTED));
    h.wait_shown(TITLE).await;
    let attrs = |v: &str| json!({"type": "runAttributesChanged", "gameId": GAME, "runId": "r1", "attributes": {"private": v}});
    h.event(attrs("true"));
    h.wait_cleared().await;
    h.event(attrs("yes"));
    h.wait_shown(TITLE).await;
    h.event(attrs("true"));
    h.wait_cleared().await;
    h.event(
        json!({"type": "runAttributesChanged", "gameId": GAME, "runId": "r1", "attributes": {}}),
    );
    h.wait_shown(TITLE).await;
}

#[tokio::test(start_paused = true)]
async fn rich_presence_full_map_replaces_fields_and_empty_clears() {
    let h = ready(json!({}), host(), GAME, TITLE).await;
    h.event(run_started(GAME, "r1", &[100], STARTED));
    h.wait_shown(TITLE).await;
    h.event(rich_presence(
        GAME,
        "r1",
        json!({"status": "Exploring Greenpath"}),
    ));
    h.wait_activity(|a| a["details"] == "Exploring Greenpath")
        .await;
    h.event(rich_presence(GAME, "r1", json!({"status": "Boss fight"})));
    h.wait_activity(|a| a["details"] == "Boss fight").await;
    h.event(rich_presence(GAME, "r1", json!({})));
    h.wait_activity(|a| a["name"] == TITLE && a.get("details").is_none())
        .await;
    // `status` of the event counts when the fields have none.
    let mut with_status = rich_presence(GAME, "r1", json!({}));
    with_status["status"] = json!("In the menu");
    h.event(with_status);
    h.wait_activity(|a| a["details"] == "In the menu").await;
}

fn achievement(display_name: Option<&str>, at: u64) -> Value {
    let mut e = json!({"type": "achievementUnlocked", "gameId": GAME, "apiName": "ACH_1",
                       "unlockedAtMs": at, "source": "steam"});
    if let Some(name) = display_name {
        e["displayName"] = json!(name);
    }
    e
}

#[tokio::test(start_paused = true)]
async fn achievement_with_display_name_flashes_for_the_set_seconds() {
    let h = ready(json!({"achievementFlashSeconds": 10}), host(), GAME, TITLE).await;
    h.event(run_started(GAME, "r1", &[100], STARTED));
    h.wait_shown(TITLE).await;
    let at = h.now_ms();
    h.event(achievement(Some("Falsehood"), at));
    h.wait_activity(|a| a["state"] == "Achievement unlocked: Falsehood")
        .await;
    let shown_at = tokio::time::Instant::now();
    h.wait_activity(|a| a["name"] == TITLE && a.get("state").is_none())
        .await;
    let lasted = tokio::time::Instant::now() - shown_at;
    assert!(
        lasted.as_secs() >= 9 && lasted.as_secs() <= 11,
        "{lasted:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn achievement_without_display_name_does_not_flash() {
    let h = ready(json!({"achievementFlashSeconds": 10}), host(), GAME, TITLE).await;
    h.event(run_started(GAME, "r1", &[100], STARTED));
    h.wait_shown(TITLE).await;
    let sent = h.activities().len();
    h.event(achievement(None, h.now_ms()));
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    assert_eq!(h.activities().len(), sent);
    assert!(!h.activities().iter().any(|a| a["state"].is_string()));
}

#[tokio::test(start_paused = true)]
async fn game_changed_refetches_the_game() {
    let h = ready(json!({}), host(), GAME, TITLE).await;
    h.event(run_started(GAME, "r1", &[100], STARTED));
    h.wait_shown(TITLE).await;
    h.game(
        GAME,
        Reply::Result(game_json(GAME, "Hollow Knight: Silksong")),
    );
    h.event(json!({"type": "gameChanged", "gameId": GAME}));
    h.wait_shown("Hollow Knight: Silksong").await;
    assert_eq!(h.requests("getGame").len(), 2);
    // A game without a live run is not fetched.
    h.event(json!({"type": "gameChanged", "gameId": "g-other"}));
    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    assert_eq!(h.requests("getGame").len(), 2);
}

#[tokio::test(start_paused = true)]
async fn game_extension_settings_changed_refetches_and_applies_settings() {
    let h = ready(json!({}), host(), GAME, TITLE).await;
    h.event(run_started(GAME, "r1", &[100], STARTED));
    h.wait_shown(TITLE).await;
    let settings = json!({"line2": {"preset": "custom", "template": "Played on {platform}"}});
    h.game(
        GAME,
        Reply::Result(game_with_settings(GAME, TITLE, settings)),
    );
    h.event(json!({"type": "gameExtensionSettingsChanged", "gameId": GAME}));
    h.wait_activity(|a| a["state"] == "Played on Steam").await;
}

#[tokio::test(start_paused = true)]
async fn unknown_event_types_and_bad_params_are_ignored() {
    let mut h = ready(json!({}), host(), GAME, TITLE).await;
    h.event(json!({"type": "statsUpdated", "gameId": GAME, "platform": "steam", "stats": {}}));
    h.event(json!({"type": "brandNew", "gameId": GAME}));
    h.event(json!({"type": "runStarted", "gameId": GAME, "runId": "r1", "pids": "x"}));
    h.event(json!("not an object"));
    let status = h.request("status", json!({})).await;
    assert!(status.get("result").is_some());
    assert!(h.requests("getGame").is_empty());
    let logs = h.logs();
    let ignored: Vec<_> = logs.iter().filter(|l| l.contains("ignored a")).collect();
    assert_eq!(ignored.len(), 1, "{logs:?}");
    assert!(ignored[0].contains("runStarted"));
}

#[tokio::test(start_paused = true)]
async fn events_of_an_ended_run_are_ignored() {
    let h = ready(json!({}), host(), GAME, TITLE).await;
    h.event(run_started(GAME, "r1", &[100], STARTED));
    h.wait_shown(TITLE).await;
    h.event(run_ended(GAME, "r1"));
    h.wait_cleared().await;
    let sent = h.activities().len();
    h.event(rich_presence(GAME, "r1", json!({"status": "Late"})));
    h.event(pids_changed(GAME, "r1", &[5]));
    h.event(
        json!({"type": "runAttributesChanged", "gameId": GAME, "runId": "r1", "attributes": {}}),
    );
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    assert_eq!(h.activities().len(), sent);
    assert_eq!(h.requests("getGame").len(), 1);
}

#[tokio::test(start_paused = true)]
async fn catch_up_run_started_then_rich_presence_right_after_initialize() {
    let mut h = support::engine::Harness::start(json!({}));
    h.game(GAME, Reply::Result(game_json(GAME, TITLE)));
    h.initialize(host()).await;
    h.event(run_started(GAME, "r-live", &[100], STARTED));
    h.event(rich_presence(
        GAME,
        "r-live",
        json!({"status": "Resting at a bench"}),
    ));
    h.wait_activity(|a| a["name"] == TITLE && a["details"] == "Resting at a bench")
        .await;
}

#[tokio::test(start_paused = true)]
async fn two_runs_show_the_latest_started_and_fall_back_when_it_ends() {
    let h = ready(json!({}), host(), GAME, TITLE).await;
    h.game("g-cel", Reply::Result(game_json("g-cel", "Celeste")));
    h.event(run_started(GAME, "r1", &[100], STARTED));
    h.event(run_started("g-cel", "r2", &[200], STARTED + 1000));
    h.wait_shown("Celeste").await;
    h.event(run_ended("g-cel", "r2"));
    h.wait_shown(TITLE).await;
}
