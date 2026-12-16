//! Canned engine messages: `getGame` results and `event` params.

use serde_json::{json, Value};

use super::NOW;

/// A canned `getGame` result: https and non-https art, store, website and other links, a
/// Steam id, playtime, achievements, device and empty settings.
pub fn game_json(game_id: &str, title: &str) -> Value {
    json!({
        "gameId": game_id,
        "title": title,
        "platform": "Steam",
        "tags": ["Metroidvania"],
        "collections": ["Favorites"],
        "links": [
            {"kind": "other", "label": "Mine", "url": "https://example.com/mine"},
            {"kind": "store", "url": "https://store.steampowered.com/app/367520"},
            {"kind": "website", "url": "https://www.hollowknight.com"},
            {"kind": "store", "url": "https://store.example.com/second"}
        ],
        "providerIds": {"steam": "367520"},
        "artwork": {
            "cover": {"url": "https://cdn.example.com/hk/cover.jpg", "path": "C:/art/cover.jpg"},
            "hero": {"path": "C:/art/hero.jpg"},
            "icon": {"url": "http://cdn.example.com/hk/icon.png"}
        },
        "playtime": {"totalSeconds": 7200, "sessionCount": 3, "lastPlayedAtMs": 1_699_000_000_000u64},
        "achievements": {"unlocked": 12, "total": 40},
        "device": {"deviceId": "dev-1", "name": "Desk PC"},
        "settings": {}
    })
}

/// `game_json` with these settings.
pub fn game_with_settings(game_id: &str, title: &str, settings: Value) -> Value {
    let mut game = game_json(game_id, title);
    game["settings"] = settings;
    game
}

pub fn run_started(game_id: &str, run_id: &str, pids: &[u32], started_at_ms: u64) -> Value {
    json!({"type": "runStarted", "gameId": game_id, "runId": run_id, "pids": pids,
           "startedAtMs": started_at_ms, "attributes": {}})
}

pub fn run_ended(game_id: &str, run_id: &str) -> Value {
    json!({"type": "runEnded", "gameId": game_id, "runId": run_id,
           "endedAtMs": NOW, "sessionSeconds": 60})
}

pub fn rich_presence(game_id: &str, run_id: &str, fields: Value) -> Value {
    json!({"type": "richPresence", "gameId": game_id, "runId": run_id,
           "platform": "steam", "fields": fields})
}

pub fn pids_changed(game_id: &str, run_id: &str, pids: &[u32]) -> Value {
    json!({"type": "runPidsChanged", "gameId": game_id, "runId": run_id, "pids": pids})
}
