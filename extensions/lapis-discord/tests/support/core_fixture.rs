//! Core's vendored Service fixtures (`fixtures/core/sidecar/`, lapis-core v0.1.0-beta.11):
//! loading, the exchange steps (`send` = engine to sidecar, `expect` = sidecar to engine),
//! and the folders lapis-discord replays.

use std::path::PathBuf;

use serde_json::Value;

/// The vendored sidecar fixtures.
pub fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/core/sidecar")
}

/// One fixture (`folder/name`, without `.json`).
pub fn load(name: &str) -> Value {
    let path = dir().join(format!("{name}.json"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{name}: {e}"));
    serde_json::from_str(&text).unwrap()
}

/// The exchange steps of a fixture.
pub fn steps(name: &str) -> Vec<Value> {
    load(name)["exchange"].as_array().unwrap().clone()
}

/// Every `send` message of a fixture, in order.
pub fn sends(name: &str) -> Vec<Value> {
    steps(name)
        .iter()
        .filter_map(|s| s.get("send").cloned())
        .collect()
}

/// Every `expect` message of a fixture, in order.
pub fn expects(name: &str) -> Vec<Value> {
    steps(name)
        .iter()
        .filter_map(|s| s.get("expect").cloned())
        .collect()
}

/// The params of the fixture's first `send` (an `event` fixture's event).
pub fn event_params(name: &str) -> Value {
    sends(name)[0]["params"].clone()
}

/// The fixture's `send` answer with `id` (the id the sidecar used) in place of its own.
pub fn answer_with_id(mut send: Value, id: &Value) -> String {
    send["id"] = id.clone();
    send.to_string()
}

/// The fixture names (`folder/name`) of one folder, sorted.
pub fn names(folder: &str) -> Vec<String> {
    let mut found: Vec<String> = std::fs::read_dir(dir().join(folder))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter_map(|f| f.strip_suffix(".json").map(|n| format!("{folder}/{n}")))
        .collect();
    found.sort();
    found
}
