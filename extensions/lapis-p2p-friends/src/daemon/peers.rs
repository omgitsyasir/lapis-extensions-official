//! `v1.peers.list`: the trusted peers with their role, state and announced features.

use serde::Deserialize;
use serde_json::{json, Value};

use super::{channel_error, DaemonChannel};
use crate::channel::{ChannelError, PeerId, PeerInfo, Role};

/// The members of `peers.Status` this crate reads; everything else is ignored.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Status {
    device_id: Option<String>,
    name: Option<String>,
    role: Option<String>,
    state: Option<String>,
    features: Option<Vec<String>>,
}

/// Connected directly (LAN or WAN) or through a relay.
pub fn is_online(state: &str) -> bool {
    matches!(state, "connected-lan" | "connected-wan" | "relayed")
}

/// Reads the peers of a `v1.peers.list` result (a bare list or `{"peers": [...]}`). An entry
/// without a valid device id is skipped.
pub fn parse_peers(result: Value) -> Vec<PeerInfo> {
    let list = match result {
        Value::Object(mut o) => o.remove("peers").unwrap_or(Value::Null),
        other => other,
    };
    let Value::Array(items) = list else {
        return Vec::new();
    };
    items
        .into_iter()
        .filter_map(|item| {
            let status: Status = serde_json::from_value(item).ok()?;
            Some(PeerInfo {
                device_id: PeerId::parse(status.device_id.as_deref()?)?,
                name: status.name.unwrap_or_default(),
                role: Role::new(status.role.unwrap_or_default()),
                online: status.state.as_deref().is_some_and(is_online),
                last_seen_at_ms: None,
                features: status.features.unwrap_or_default(),
            })
        })
        .collect()
}

impl DaemonChannel {
    pub(super) async fn list_peers(&self) -> Result<Vec<PeerInfo>, ChannelError> {
        let result = self
            .call("v1.peers.list", json!({}))
            .await
            .map_err(channel_error)?;
        Ok(parse_peers(result))
    }
}
