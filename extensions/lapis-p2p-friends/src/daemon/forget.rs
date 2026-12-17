//! The removal of a `restricted` peer: `v1.peers.remove {deviceId, ifRole: "restricted"}`
//! (lapis-p2p v0.2.0), where the daemon checks the role and removes in one step.
//!
//! An older daemon decodes strictly and refuses `ifRole`, so nothing is ever removed there.
//! A refusal carries no typed reason here: `v1.config.get {}` explains it, and no second
//! removal is ever tried.

use lapis_p2p::daemon::RpcError;
use serde_json::{json, Value};

use super::DaemonChannel;
use crate::channel::{PeerId, RemoveError, Role, INVALID};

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

fn other(e: RpcError) -> RemoveError {
    match e {
        RpcError::Unavailable(_) => RemoveError::Unavailable,
        RpcError::Rpc { code, message } => RemoveError::Failed { code, message },
    }
}

/// Why a removal refused with `code` was refused, as the config tells it.
fn explain(config: &Value, peer: &PeerId, code: i64, message: String) -> RemoveError {
    let peers = match config.get("peers") {
        Some(Value::Array(entries)) => entries.as_slice(),
        Some(Value::Null) => &[],
        _ => return RemoveError::Failed { code, message },
    };
    let id = Some(peer.as_str());
    let mut own = peers
        .iter()
        .filter(|entry| entry.get("deviceId").and_then(Value::as_str) == id)
        .peekable();
    if own.peek().is_none() {
        RemoveError::NotFound
    } else if own.any(|entry| !role_of(entry).is_restricted()) {
        RemoveError::NotRestricted
    } else if code == INVALID {
        RemoveError::Unsupported
    } else {
        RemoveError::Failed { code, message }
    }
}

impl DaemonChannel {
    pub(super) async fn daemon_remove_restricted_peer(
        &self,
        peer: &PeerId,
    ) -> Result<(), RemoveError> {
        let params = json!({ "deviceId": peer.as_str(), "ifRole": "restricted" });
        match self.call("v1.peers.remove", params).await {
            Ok(_) => {
                self.forget_pair(peer);
                Ok(())
            }
            Err(RpcError::Rpc { code, message }) => {
                let config = self.call("v1.config.get", json!({})).await;
                Err(explain(&config.map_err(other)?, peer, code, message))
            }
            Err(e) => Err(other(e)),
        }
    }
}
