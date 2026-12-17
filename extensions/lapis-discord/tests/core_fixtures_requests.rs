//! Core's `service-requests/*` fixtures (v0.1.0-beta.10): the sidecar is the caller. Its
//! request must equal the fixture's `expect` apart from `id`, and the fixture's `send`, with
//! the id the sidecar used, is answered as the contract says. The run that leads to each
//! request is core's `runStarted` fixture (its `gameId` swapped for `get-game-not-found`),
//! made public with an empty `runAttributesChanged`.

mod support;

use std::time::Duration;

use lapis_discord::contract::requests::classify;
use lapis_discord::contract::{game, presence_text};
use lapis_discord::service::EngineError;
use serde_json::{json, Value};
use support::core_fixture::{answer_with_id, event_params, expects, sends};
use support::engine::{Harness, Reply, Req};
use support::{until, APP};

const GID: &str = "00000000-0000-4000-8000-000000000001";
const TITLE: &str = "Example Quest";

fn fixture(name: &str) -> String {
    format!("service-requests/{name}")
}

async fn started(host: Value) -> Harness {
    let mut h = Harness::start(json!({}));
    h.initialize(host).await;
    h
}

fn run(h: &Harness, game_id: &str) {
    let mut started = event_params("service-events/run-started");
    started["gameId"] = json!(game_id);
    h.event(started);
    h.event(json!({"type": "runAttributesChanged", "gameId": game_id,
                   "runId": "00000000-0000-4000-8000-0000000000a1", "attributes": {}}));
}

/// The `n`th request of `method`, once sent.
async fn nth(h: &Harness, method: &str, n: usize) -> Req {
    until(|| h.requests(method).len() > n).await;
    h.requests(method)[n].clone()
}

/// The request equals the fixture's `expect` apart from `id`; the fixture's `send` answers it.
fn check_and_answer(h: &Harness, req: &Req, name: &str) {
    let want = &expects(&fixture(name))[0];
    assert_eq!(want["jsonrpc"], "2.0");
    assert_eq!(req.method, want["method"], "{name}");
    assert_eq!(req.params, want["params"], "{name}");
    assert!(req.id.is_string(), "the sidecar's own ids are strings");
    h.send_raw(&answer_with_id(sends(&fixture(name))[0].clone(), &req.id));
}

fn last_problem(h: &Harness) -> Value {
    h.statuses()
        .last()
        .map(|s| s["problem"]["code"].clone())
        .unwrap_or_default()
}

#[tokio::test(start_paused = true)]
async fn get_game_fixture_request_and_result() {
    let h = started(json!({"applicationId": APP})).await;
    run(&h, GID);
    let req = nth(&h, "getGame", 0).await;
    check_and_answer(&h, &req, "get-game");
    h.wait_shown(TITLE).await;
    let result = &sends(&fixture("get-game"))[0]["result"];
    let dto = game::parse(result).unwrap();
    assert_eq!(dto.game_id, GID);
    let kinds: Vec<&str> = dto.links.iter().map(|l| l.kind.as_str()).collect();
    assert_eq!(kinds, ["store", "website", "other"]);
    assert_eq!(dto.links[2].label.as_deref(), Some("Wiki"));
    assert_eq!(dto.provider_ids["example"], "ex-1001");
    let cover = dto.artwork.cover.unwrap();
    assert_eq!(
        cover.url.as_deref(),
        Some("https://img.example.com/cover.jpg")
    );
    assert_eq!(cover.path.as_deref(), Some("/data/media/cover.jpg"));
    assert_eq!(dto.artwork.icon.unwrap().url, None);
    assert_eq!(
        (dto.playtime.total_seconds, dto.playtime.session_count),
        (7200, 3)
    );
    assert_eq!(dto.playtime.last_played_at_ms, Some(1_766_000_000_000));
    assert_eq!(
        dto.achievements.map(|a| (a.unlocked, a.total)),
        Some((4, 20))
    );
    assert_eq!(dto.device_name.as_deref(), Some("Desk"));
    assert_eq!(dto.settings, *result["settings"].as_object().unwrap());
    let activity = h.last_activity().unwrap();
    assert_eq!(
        activity["assets"]["large_image"],
        "https://img.example.com/cover.jpg"
    );
}

#[tokio::test(start_paused = true)]
async fn get_game_not_found_fixture() {
    let h = started(json!({"applicationId": APP})).await;
    let gone = "00000000-0000-4000-8000-0000000000ff";
    run(&h, gone);
    let req = nth(&h, "getGame", 0).await;
    check_and_answer(&h, &req, "get-game-not-found");
    until(|| h.logs().iter().any(|l| l.contains("not found"))).await;
    tokio::time::sleep(Duration::from_secs(400)).await;
    assert_eq!(
        h.requests("getGame").len(),
        1,
        "an unknown game is not asked again"
    );
    assert!(h.requests("getPresenceText").is_empty());
    assert!(h.activities().iter().all(|a| a["name"] != TITLE));
    assert!(last_problem(&h).is_null());
}

#[tokio::test(start_paused = true)]
async fn get_presence_text_fixture_and_null() {
    let h = started(json!({"applicationId": APP, "language": "de-DE"})).await;
    let mut result = sends(&fixture("get-game"))[0]["result"].clone();
    result["settings"] = json!({});
    h.game(GID, Reply::Result(result));
    run(&h, GID);
    let req = nth(&h, "getPresenceText", 0).await;
    check_and_answer(&h, &req, "get-presence-text");
    let dto = presence_text::parse(&sends(&fixture("get-presence-text"))[0]["result"])
        .unwrap()
        .unwrap();
    assert_eq!(
        (dto.provider.as_str(), dto.format.as_str()),
        ("example", "plain")
    );
    assert_eq!(dto.tokens["menu"], "Hauptmenue");
    let fallback = dto.fallback.unwrap();
    assert_eq!(
        (fallback.language.as_str(), fallback.tokens.len()),
        ("en", 2)
    );
    assert_eq!(
        (dto.fetched_at_ms, dto.max_age_seconds),
        (Some(1_766_000_000_000), Some(3600))
    );
    // Another format is kept as an empty table: not asked again.
    tokio::time::sleep(Duration::from_secs(400)).await;
    assert_eq!(h.requests("getPresenceText").len(), 1);
    // `null` (no provider has tokens) is a value, asked again after 15 s.
    h.notify(
        "hostParamsChanged",
        json!({"hostParams": {"applicationId": APP, "language": "fr"}}),
    );
    let req = nth(&h, "getPresenceText", 1).await;
    check_and_answer(&h, &req, "get-presence-text-null");
    assert_eq!(presence_text::parse(&Value::Null), Ok(None));
    let again = nth(&h, "getPresenceText", 2).await;
    assert_eq!((again.at - req.at).as_secs(), 15);
    assert_eq!(again.params, req.params);
    assert!(last_problem(&h).is_null());
}

#[tokio::test(start_paused = true)]
async fn no_library_fixture_sets_the_problem() {
    let h = started(json!({"applicationId": APP})).await;
    run(&h, GID);
    let req = nth(&h, "getGame", 0).await;
    check_and_answer(&h, &req, "no-library");
    until(|| last_problem(&h) == "discord.library-missing").await;
    tokio::time::sleep(Duration::from_secs(400)).await;
    assert_eq!(h.requests("getGame").len(), 1, "-32601 is not retried");
    assert!(h.activities().iter().all(|a| a["name"] != TITLE));
}

#[tokio::test(start_paused = true)]
async fn rate_limited_fixture_retries() {
    let h = started(json!({"applicationId": APP})).await;
    run(&h, GID);
    let req = nth(&h, "getGame", 0).await;
    check_and_answer(&h, &req, "rate-limited");
    let retry = nth(&h, "getGame", 1).await;
    assert_eq!(retry.params, req.params);
    assert_ne!(retry.id, req.id);
    assert_eq!((retry.at - req.at).as_secs(), 1);
    check_and_answer(&h, &retry, "get-game");
    h.wait_shown(TITLE).await;
}

/// The sidecar never calls a method the engine lacks; the fixture's shape and the meaning of
/// its error are checked.
#[test]
fn unknown_method_fixture_shape() {
    let want = &expects(&fixture("unknown-method"))[0];
    assert_eq!(want["method"], "x.unknown");
    assert!(want["params"].is_object());
    let error = &sends(&fixture("unknown-method"))[0]["error"];
    assert_eq!(error["code"], -32601);
    assert!(error.get("data").is_none());
    let code = error["code"].as_i64().unwrap();
    assert_eq!(classify(code, None), EngineError::LibraryMissing);
    let codes = [
        ("get-game-not-found", EngineError::NotFound),
        ("rate-limited", EngineError::RateLimited),
        ("no-library", EngineError::LibraryMissing),
    ];
    for (name, meaning) in codes {
        let e = &sends(&fixture(name))[0]["error"];
        let data = e["data"]["code"].as_str();
        assert_eq!(
            classify(e["code"].as_i64().unwrap(), data),
            meaning,
            "{name}"
        );
    }
}

/// `getPresenceText` answers in the shape of a provider's `presenceText` result plus
/// `provider`: every one of core's provider results reads with it.
#[test]
fn presence_text_fixture_results_parse_with_a_provider() {
    for name in ["ok", "english", "empty", "over-limit"] {
        let mut result = expects(&format!("presenceText/{name}"))[0]["result"].clone();
        result["provider"] = json!("example");
        let dto = presence_text::parse(&result).unwrap().unwrap();
        assert_eq!(
            (dto.provider.as_str(), dto.format.as_str()),
            ("example", "plain")
        );
        assert_eq!(dto.language, result["language"]);
        assert_eq!(
            dto.tokens.len(),
            result["tokens"].as_object().unwrap().len()
        );
        assert_eq!(dto.fetched_at_ms, Some(1_766_000_000_000));
    }
}
