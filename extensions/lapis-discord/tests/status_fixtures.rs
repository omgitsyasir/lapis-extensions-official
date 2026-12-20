//! `fixtures/discord/status-*.json`: the sidecar's real `status` answer equals each fixture
//! for the matching state (the files the launcher's bundling check can replay).

mod support;

use serde_json::{json, Value};
use support::engine::{ready, Harness, Reply};
use support::events::run_started;
use support::{until, APP, STARTED};

const GAME: &str = "g-hk";
const TITLE: &str = "Hollow Knight";

fn fixture(name: &str) -> Value {
    let path = format!(
        "{}/../../fixtures/discord/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[tokio::test(start_paused = true)]
async fn status_connected_and_showing_matches_its_fixture() {
    let mut h = Harness::start(json!({}));
    h.game(GAME, Reply::Result(support::events::game_json(GAME, TITLE)));
    h.initialize(json!({ "applicationId": APP })).await;
    h.event(run_started(GAME, "r1", &[1], STARTED));
    h.wait_shown(TITLE).await;
    until(|| h.statuses().last().is_some_and(|s| s["showing"] == true)).await;
    let status = h.request("status", json!({})).await;
    assert_eq!(status["result"]["detected"], true);
    // Keep the shared fixtures untouched: they predate `detected` and are verified without it.
    let mut result = status["result"].clone();
    result.as_object_mut().unwrap().remove("detected");
    assert_eq!(result, fixture("status-connected-showing.json"));
}

#[tokio::test(start_paused = true)]
async fn status_application_id_missing_matches_its_fixture() {
    let mut h = ready(json!({}), json!({}), GAME, TITLE).await;
    h.event(run_started(GAME, "r1", &[1], STARTED));
    until(|| !h.statuses().is_empty()).await;
    let status = h.request("status", json!({})).await;
    assert_eq!(status["result"]["detected"], false);
    // Keep the shared fixtures untouched: they predate `detected` and are verified without it.
    let mut result = status["result"].clone();
    result.as_object_mut().unwrap().remove("detected");
    assert_eq!(
        result,
        fixture("status-disconnected-application-id-missing.json")
    );
}

#[tokio::test(start_paused = true)]
async fn status_library_missing_matches_its_fixture() {
    let mut h = Harness::start(json!({}));
    h.game(GAME, Reply::Error(-32601, None));
    h.initialize(json!({ "applicationId": APP })).await;
    h.event(run_started(GAME, "r1", &[1], STARTED));
    until(|| {
        h.statuses()
            .last()
            .is_some_and(|s| s["problem"]["code"] == "discord.library-missing")
    })
    .await;
    let status = h.request("status", json!({})).await;
    assert_eq!(status["result"]["detected"], false);
    // Keep the shared fixtures untouched: they predate `detected` and are verified without it.
    let mut result = status["result"].clone();
    result.as_object_mut().unwrap().remove("detected");
    assert_eq!(result, fixture("status-disconnected-library-missing.json"));
}
