//! Typed wrappers for the peer and config calls of the device-group library (pairing and
//! roles belong to the host).
//!
//! The daemon decodes params strictly (an unknown member is an error), so every wrapper
//! sends exactly the documented members and omits absent optionals instead of sending `null`.

use serde::de::DeserializeOwned;
use serde_json::{json, Value};

use super::rpc::{Daemon, RpcError};
use super::types::PeerStatus;

/// Parses a result, or fails with the JSON-RPC internal-error code.
pub(crate) fn decode<T: DeserializeOwned>(method: &str, value: Value) -> Result<T, RpcError> {
    serde_json::from_value(value).map_err(|e| RpcError::Rpc {
        code: -32603,
        message: format!("unreadable daemon answer to {method}: {e}"),
    })
}

/// A list result that is either a bare array or `{"<key>": [...]}`.
pub(crate) fn decode_list<T: DeserializeOwned>(
    method: &str,
    value: Value,
    key: &str,
) -> Result<Vec<T>, RpcError> {
    let list = match value {
        Value::Object(mut o) => o.remove(key).unwrap_or(Value::Null),
        other => other,
    };
    decode(method, list)
}

/// `v1.peers.list {}`: every trusted peer.
pub fn peers_list(d: &dyn Daemon) -> Result<Vec<PeerStatus>, RpcError> {
    let method = "v1.peers.list";
    decode_list(method, d.call(method, json!({}))?, "peers")
}

/// `v1.config.get {path?}`; paths are dotted or RFC 6901 pointers, passed verbatim.
pub fn config_get(d: &dyn Daemon, path: Option<&str>) -> Result<Value, RpcError> {
    let params = match path {
        Some(path) => json!({ "path": path }),
        None => json!({}),
    };
    d.call("v1.config.get", params)
}

/// `v1.config.set {path, value}`.
pub fn config_set(d: &dyn Daemon, path: &str, value: &Value) -> Result<(), RpcError> {
    d.call("v1.config.set", json!({ "path": path, "value": value }))
        .map(drop)
}

/// `v1.config.unset {path}`.
pub fn config_unset(d: &dyn Daemon, path: &str) -> Result<(), RpcError> {
    d.call("v1.config.unset", json!({ "path": path })).map(drop)
}

#[cfg(test)]
#[path = "api_tests.rs"]
pub(crate) mod tests;
