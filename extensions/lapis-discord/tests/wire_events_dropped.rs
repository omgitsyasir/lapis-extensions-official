//! `eventsDropped`: the state may be stale, so games are read again, focus is unknown until
//! the next pids, and rich presence stays until the next one.

mod support;

use serde_json::{json, Value};
use support::engine::{ready, Reply};
use support::events::{game_json, pids_changed, rich_presence, run_started};
use support::{until, APP, STARTED};

const GAME: &str = "g-hk";
const TITLE: &str = "Hollow Knight";

fn dropped(count: u64) -> Value {
    json!({"type": "eventsDropped", "count": count})
}

fn get_games(h: &support::engine::Harness, game: &str) -> usize {
    h.requests("getGame")
        .iter()
        .filter(|r| r.params["gameId"] == game)
        .count()
}

#[tokio::test(start_paused = true)]
async fn events_dropped_refetches_every_live_game() {
    let h = ready(json!({}), json!({"applicationId": APP}), GAME, TITLE).await;
    h.game("g-cel", Reply::Result(game_json("g-cel", "Celeste")));
    h.event(run_started(GAME, "r1", &[100], STARTED));
    h.event(run_started("g-cel", "r2", &[200], STARTED + 1));
    h.wait_shown("Celeste").await;
    assert_eq!((get_games(&h, GAME), get_games(&h, "g-cel")), (1, 1));
    h.event(dropped(1500));
    until(|| get_games(&h, GAME) == 2 && get_games(&h, "g-cel") == 2).await;
    let logs = h.logs();
    assert_eq!(
        logs.iter()
            .filter(|l| l.contains("dropped 1500 events"))
            .count(),
        1,
        "{logs:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn events_dropped_keeps_rich_presence_until_the_next_one() {
    let h = ready(json!({}), json!({"applicationId": APP}), GAME, TITLE).await;
    h.event(run_started(GAME, "r1", &[100], STARTED));
    h.event(rich_presence(GAME, "r1", json!({"status": "Greenpath"})));
    h.wait_activity(|a| a["details"] == "Greenpath").await;
    h.event(dropped(2));
    until(|| h.requests("getGame").len() == 2).await;
    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    assert_eq!(h.last_activity().unwrap()["details"], "Greenpath");
    h.event(rich_presence(GAME, "r1", json!({"status": "Crossroads"})));
    h.wait_activity(|a| a["details"] == "Crossroads").await;
}

#[tokio::test(start_paused = true)]
async fn events_dropped_makes_focus_unknown_until_pids_arrive() {
    let config = json!({"hideUnfocused": true});
    let h = ready(config, json!({"applicationId": APP}), GAME, TITLE).await;
    h.probe.set(Some(999), None);
    h.event(run_started(GAME, "r1", &[100], STARTED));
    until(|| h.probe.reads() > 0).await;
    until(|| h.last_activity().is_none_or(|a| a.is_null())).await;
    // Stale pids: focus is unknown, which never hides.
    h.event(dropped(1));
    h.wait_shown(TITLE).await;
    // Fresh pids that still do not hold the foreground process hide it again.
    h.event(pids_changed(GAME, "r1", &[100, 101]));
    h.wait_cleared().await;
}
