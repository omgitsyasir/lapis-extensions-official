//! Check-and-remove of a peer: `v1.config.get {withVersion}` and
//! `v1.peers.remove {deviceId, ifVersion}` (lapis-p2p v0.2.0 A6).
//!
//! An older daemon decodes strictly and refuses `withVersion`: it cannot check and remove in one
//! step, so nothing is ever removed there.

use std::collections::BTreeMap;

use lapis_p2p::daemon::RpcError;
use serde_json::{json, Value};

use super::DaemonChannel;
use crate::channel::{PeerId, RemoveError, Role, RoleSnapshot, INVALID};

/// `-32002`: the config is no longer at `ifVersion`.
const CONFLICT: i64 = -32002;
/// Hex characters of a config version.
const VERSION_LEN: usize = 16;

fn is_version(text: &str) -> bool {
    text.len() == VERSION_LEN && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The role of one `peers` entry of the config, which leaves `restricted` out.
fn role_of(entry: &Value) -> Role {
    match entry.get("role") {
        None => Role::restricted(),
        Some(Value::String(name)) if name.is_empty() => Role::restricted(),
        Some(Value::String(name)) => Role::new(name.as_str()),
        // Not a role name: never taken for `restricted`.
        Some(_) => Role::new("unreadable"),
    }
}

/// A `{version, value}` result; `None` without a config version. No `peers` means no peers.
fn parse_snapshot(result: &Value) -> Option<RoleSnapshot> {
    let version = result.get("version")?.as_str().filter(|v| is_version(v))?;
    let peers = result.pointer("/value/peers").and_then(Value::as_array);
    let mut roles = BTreeMap::new();
    for entry in peers.into_iter().flatten() {
        let id = entry.get("deviceId").and_then(Value::as_str);
        if let Some(id) = id.and_then(PeerId::parse) {
            roles.insert(id, role_of(entry));
        }
    }
    Some(RoleSnapshot {
        version: version.to_owned(),
        roles,
    })
}

fn other(e: RpcError) -> RemoveError {
    match e {
        RpcError::Unavailable(_) => RemoveError::Unavailable,
        RpcError::Rpc { code, message } => RemoveError::Failed { code, message },
    }
}

impl DaemonChannel {
    pub(super) async fn daemon_role_snapshot(&self) -> Result<RoleSnapshot, RemoveError> {
        let params = json!({ "withVersion": true });
        let result = self.call("v1.config.get", params).await;
        let result = result.map_err(|e| match e {
            RpcError::Rpc { code: INVALID, .. } => RemoveError::Unsupported,
            e => other(e),
        })?;
        parse_snapshot(&result).ok_or(RemoveError::Unsupported)
    }

    pub(super) async fn daemon_remove_peer_if(
        &self,
        peer: &PeerId,
        version: &str,
    ) -> Result<(), RemoveError> {
        // The daemon reads an empty `ifVersion` as "no check": never send one.
        if !is_version(version) {
            return Err(RemoveError::Unsupported);
        }
        let params = json!({ "deviceId": peer.as_str(), "ifVersion": version });
        match self.call("v1.peers.remove", params).await {
            Ok(_) => {
                self.forget_pair(peer);
                Ok(())
            }
            Err(RpcError::Rpc { code: CONFLICT, .. }) => Err(RemoveError::Stale),
            Err(RpcError::Rpc { code: INVALID, .. }) => Err(RemoveError::NotFound),
            Err(e) => Err(other(e)),
        }
    }
}
