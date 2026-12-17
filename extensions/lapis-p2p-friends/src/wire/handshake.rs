//! `initialize`: the first call after every start. The answer is always `{protocolVersion: 1}`;
//! the host decides whether it can talk to that.
//!
//! This is the only place that knows what a friends sidecar reads from the `initialize`
//! params (decision Q1: nothing). `hostParams` and every unknown member are ignored and never
//! logged. The kind the host believes it started is only compared in a log line.

use serde_json::{json, Value};

/// The protocol version this sidecar speaks.
pub const PROTOCOL_VERSION: u64 = 1;

/// The `kind` the host named in `initialize`, when it is a string.
pub fn host_kind(params: &Value) -> Option<&str> {
    params.get("kind").and_then(Value::as_str)
}

/// The result of `initialize`.
pub fn answer() -> Value {
    json!({ "protocolVersion": PROTOCOL_VERSION })
}

/// A log line when the host started this sidecar as another kind than `Service`.
pub fn kind_note(params: &Value) -> Option<String> {
    match host_kind(params) {
        Some("Service") | None => None,
        Some(_) => Some("initialize named another kind than Service; serving anyway".to_owned()),
    }
}
