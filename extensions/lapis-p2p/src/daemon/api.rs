//! Typed wrappers for the peer, config and pairing calls of the device-group library.
//!
//! The daemon decodes params strictly (an unknown member is an error), so every wrapper
//! sends exactly the documented members and omits absent optionals instead of sending `null`.

use serde::de::DeserializeOwned;
use serde_json::{json, Map, Value};

use super::rpc::{Daemon, RpcError};
use super::types::{PairInfo, PeerStatus};

/// A peer role (`v1.peer.role`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Restricted,
    Full,
    Admin,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Restricted => "restricted",
            Role::Full => "full",
            Role::Admin => "admin",
        }
    }
}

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

/// `v1.peers.remove {deviceId}`.
pub fn peers_remove(d: &dyn Daemon, device_id: &str) -> Result<(), RpcError> {
    d.call("v1.peers.remove", json!({ "deviceId": device_id }))
        .map(drop)
}

/// `v1.peer.role {peer, role}`.
pub fn peer_role(d: &dyn Daemon, peer: &str, role: Role) -> Result<PeerStatus, RpcError> {
    let method = "v1.peer.role";
    let params = json!({ "peer": peer, "role": role.as_str() });
    decode(method, d.call(method, params)?)
}

/// `v1.peer.set {peer, name}` (the only member the group sets).
pub fn peer_set_name(d: &dyn Daemon, peer: &str, name: &str) -> Result<PeerStatus, RpcError> {
    let method = "v1.peer.set";
    let params = json!({ "peer": peer, "name": name });
    decode(method, d.call(method, params)?)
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

/// `v1.pair.start {mode:"invite", ttlSeconds?}`.
pub fn pair_start_invite(d: &dyn Daemon, ttl_seconds: Option<u32>) -> Result<PairInfo, RpcError> {
    let method = "v1.pair.start";
    let mut params = Map::new();
    params.insert("mode".to_owned(), json!("invite"));
    if let Some(ttl) = ttl_seconds {
        params.insert("ttlSeconds".to_owned(), json!(ttl));
    }
    decode(method, d.call(method, Value::Object(params))?)
}

/// `v1.pair.accept {code, name?}`: the answer is the other device's status.
pub fn pair_accept(d: &dyn Daemon, code: &str, name: Option<&str>) -> Result<PeerStatus, RpcError> {
    let method = "v1.pair.accept";
    let mut params = Map::new();
    params.insert("code".to_owned(), json!(code));
    if let Some(name) = name {
        params.insert("name".to_owned(), json!(name));
    }
    decode(method, d.call(method, Value::Object(params))?)
}

/// `v1.pair.cancel {sessionId}`.
pub fn pair_cancel(d: &dyn Daemon, session_id: &str) -> Result<(), RpcError> {
    d.call("v1.pair.cancel", json!({ "sessionId": session_id }))
        .map(drop)
}

#[cfg(test)]
#[path = "api_tests.rs"]
pub(crate) mod tests;
