//! The engine client: own string ids, 20 requests a second, retries and error mapping.

mod support;

use std::time::Duration;

use serde_json::json;
use support::engine::{ready, Harness, Reply};
use support::events::{game_json, run_started};
use support::{until, APP, STARTED};

const GAME: &str = "g-hk";
const TITLE: &str = "Hollow Knight";

fn host() -> serde_json::Value {
    json!({ "applicationId": APP })
}

#[tokio::test(start_paused = true)]
async fn requests_use_own_string_ids_and_answers_are_matched() {
    let mut h = Harness::start(json!({}));
    h.initialize(host()).await;
    h.event(run_started("g-a", "r1", &[1], STARTED));
    h.event(run_started("g-b", "r2", &[2], STARTED + 1));
    until(|| h.requests("getGame").len() == 2).await;
    let reqs = h.requests("getGame");
    let ids: Vec<&str> = reqs.iter().map(|r| r.id.as_str().unwrap()).collect();
    assert_eq!(ids, ["d1", "d2"]);
    // Answered in the other order, each answer reaches its own request.
    let for_game = |g: &str| {
        reqs.iter()
            .find(|r| r.params["gameId"] == g)
            .unwrap()
            .id
            .clone()
    };
    h.answer(&for_game("g-b"), Reply::Result(game_json("g-b", "Bravo")));
    h.wait_shown("Bravo").await;
    h.answer(&for_game("g-a"), Reply::Result(game_json("g-a", "Alpha")));
    h.event(support::events::run_ended("g-b", "r2"));
    h.wait_shown("Alpha").await;
    let texts = h.requests("getPresenceText");
    assert!(texts
        .iter()
        .all(|r| r.id.as_str().unwrap().starts_with('d')));
}

#[tokio::test(start_paused = true)]
async fn requests_stay_within_twenty_per_second() {
    let mut h = Harness::start(json!({}));
    h.initialize(host()).await;
    let start = tokio::time::Instant::now();
    for i in 0..45 {
        h.event(run_started(
            &format!("g-{i}"),
            &format!("r{i}"),
            &[1],
            STARTED,
        ));
    }
    until(|| h.requests("getGame").len() == 45).await;
    let times: Vec<Duration> = h.requests("getGame").iter().map(|r| r.at - start).collect();
    for (i, t) in times.iter().enumerate() {
        let window = times[i..]
            .iter()
            .filter(|u| **u - *t < Duration::from_secs(1));
        assert!(
            window.count() <= 20,
            "more than 20 in the second after {t:?}"
        );
    }
    assert!(times[44] >= Duration::from_secs(2));
    assert!(times[44] < Duration::from_secs(3));
}

#[tokio::test(start_paused = true)]
async fn rate_limited_answer_is_retried_after_a_second_at_most_three_times() {
    let mut h = Harness::start(json!({}));
    h.game(GAME, Reply::Error(-32000, Some("extension.rateLimited")));
    h.initialize(host()).await;
    h.event(run_started(GAME, "r1", &[1], STARTED));
    tokio::time::sleep(Duration::from_secs(10)).await;
    let reqs = h.requests("getGame");
    assert_eq!(reqs.len(), 4, "the first try and three retries");
    for pair in reqs.windows(2) {
        let gap = pair[1].at - pair[0].at;
        assert!(
            gap >= Duration::from_secs(1) && gap < Duration::from_millis(1100),
            "{gap:?}"
        );
    }
    let logs = h.logs();
    assert!(logs.iter().any(|l| l.contains("rate-limited")), "{logs:?}");
}

#[tokio::test(start_paused = true)]
async fn one_get_game_in_flight_per_game_and_one_rerun_when_dirty() {
    let mut h = Harness::start(json!({}));
    h.initialize(host()).await;
    h.event(run_started(GAME, "r1", &[1], STARTED));
    until(|| h.requests("getGame").len() == 1).await;
    for _ in 0..3 {
        h.event(json!({"type": "gameChanged", "gameId": GAME}));
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(h.requests("getGame").len(), 1);
    let first = h.requests("getGame")[0].id.clone();
    h.answer(&first, Reply::Result(game_json(GAME, TITLE)));
    until(|| h.requests("getGame").len() == 2).await;
    let second = h.requests("getGame")[1].id.clone();
    h.answer(&second, Reply::Result(game_json(GAME, TITLE)));
    h.wait_shown(TITLE).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(h.requests("getGame").len(), 2);
}

#[tokio::test(start_paused = true)]
async fn get_game_not_found_shows_nothing_for_that_run() {
    let h = ready(json!({}), host(), GAME, TITLE).await;
    h.game("g-gone", Reply::Error(-32000, Some("game.notFound")));
    h.event(run_started(GAME, "r1", &[1], STARTED));
    h.wait_shown(TITLE).await;
    h.event(run_started("g-gone", "r2", &[2], STARTED + 1000));
    until(|| h.requests("getGame").len() == 2).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(h.last_activity().unwrap()["name"], TITLE);
    h.event(support::events::run_ended(GAME, "r1"));
    h.wait_cleared().await;
    // No retry for an unknown game.
    tokio::time::sleep(Duration::from_secs(400)).await;
    assert_eq!(h.requests("getGame").len(), 2);
}

#[tokio::test(start_paused = true)]
async fn get_game_timeout_keeps_the_previous_facts() {
    let h = ready(json!({}), host(), GAME, TITLE).await;
    h.event(run_started(GAME, "r1", &[1], STARTED));
    h.wait_shown(TITLE).await;
    h.game(GAME, Reply::Silent);
    h.event(json!({"type": "gameChanged", "gameId": GAME}));
    until(|| h.requests("getGame").len() == 2).await;
    tokio::time::sleep(Duration::from_secs(16)).await;
    assert!(h.logs().iter().any(|l| l.contains("timeout")));
    assert_eq!(h.last_activity().unwrap()["name"], TITLE);
    // With facts there is no retry schedule.
    tokio::time::sleep(Duration::from_secs(400)).await;
    assert_eq!(h.requests("getGame").len(), 2);
}

fn last_problem(h: &Harness) -> serde_json::Value {
    h.statuses()
        .last()
        .map(|s| s["problem"]["code"].clone())
        .unwrap_or_default()
}

#[tokio::test(start_paused = true)]
async fn method_not_found_reports_library_missing_without_retries() {
    let mut h = Harness::start(json!({}));
    h.game(GAME, Reply::Error(-32601, None));
    h.initialize(host()).await;
    h.event(run_started(GAME, "r1", &[1], STARTED));
    until(|| last_problem(&h) == "discord.library-missing").await;
    // No retry schedule: nothing more is asked without a trigger.
    tokio::time::sleep(Duration::from_secs(400)).await;
    assert_eq!(h.requests("getGame").len(), 1);
    // A trigger asks again; another -32601 keeps the problem and shows nothing.
    h.event(json!({"type": "gameChanged", "gameId": GAME}));
    until(|| h.requests("getGame").len() == 2).await;
    tokio::time::sleep(Duration::from_secs(400)).await;
    assert_eq!(h.requests("getGame").len(), 2);
    assert!(h.requests("getPresenceText").is_empty());
    assert!(h.activities().is_empty());
    let status = h.request("status", json!({})).await;
    assert_eq!(
        status["result"]["problem"]["code"],
        "discord.library-missing"
    );
}

#[tokio::test(start_paused = true)]
async fn library_missing_clears_after_a_successful_engine_call() {
    let mut h = Harness::start(json!({}));
    h.game(GAME, Reply::Error(-32601, None));
    h.initialize(host()).await;
    h.event(run_started(GAME, "r1", &[1], STARTED));
    until(|| last_problem(&h) == "discord.library-missing").await;
    // getGame answers now: cleared (statusChanged), the run is shown.
    h.game(GAME, Reply::Result(game_json(GAME, TITLE)));
    h.text(GAME, "en", Reply::Result(serde_json::Value::Null));
    h.event(json!({"type": "gameChanged", "gameId": GAME}));
    h.wait_shown(TITLE).await;
    until(|| last_problem(&h).is_null()).await;
    // getPresenceText -32601 sets it again; a later `null` text answer alone clears it.
    let lang = |l: &str| json!({"hostParams": {"applicationId": APP, "language": l}});
    h.text(GAME, "de", Reply::Error(-32601, None));
    h.notify("hostParamsChanged", lang("de"));
    until(|| last_problem(&h) == "discord.library-missing").await;
    h.wait_cleared().await;
    let games = h.requests("getGame").len();
    h.text(GAME, "fr", Reply::Result(serde_json::Value::Null));
    h.notify("hostParamsChanged", lang("fr"));
    until(|| last_problem(&h).is_null()).await;
    h.wait_shown(TITLE).await;
    assert_eq!(h.requests("getGame").len(), games);
}

#[tokio::test(start_paused = true)]
async fn a_response_to_an_unknown_id_is_ignored() {
    let mut h = ready(json!({}), host(), GAME, TITLE).await;
    h.send(json!({"jsonrpc": "2.0", "id": "d77", "result": {"title": "x"}}));
    h.send(json!({"jsonrpc": "2.0", "id": 5, "error": {"code": -32000, "message": "x"}}));
    h.event(run_started(GAME, "r1", &[1], STARTED));
    h.wait_shown(TITLE).await;
    let status = h.request("status", json!({})).await;
    assert!(status["result"].is_object());
    let unknown = h
        .logs()
        .iter()
        .filter(|l| l.contains("unknown request id"))
        .count();
    assert_eq!(unknown, 2);
}
