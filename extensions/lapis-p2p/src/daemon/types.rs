//! Daemon payloads the sidecar and the device-group library read. Unknown members are
//! ignored; a missing or `null` string reads as empty.

use serde::{Deserialize, Deserializer};
use serde_json::Value;

/// A string that may be absent or `null`.
fn text<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(Option::<String>::deserialize(d)?.unwrap_or_default())
}

/// `transfer.Status` from `v1.transfer.pull` and `v1.transfer.list`.
#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct TransferStatus {
    pub id: String,
    pub direction: String,
    pub peer: String,
    pub name: String,
    pub state: String,
    pub files: i64,
    pub bytes_total: i64,
    pub bytes_done: i64,
    pub directory: Option<String>,
    pub share: Option<String>,
    pub error: Option<String>,
}

/// Negative byte counts count as zero.
pub fn clamp(n: i64) -> u64 {
    u64::try_from(n).unwrap_or(0)
}

/// Payload of `transfer.accepted`, `transfer.progress` and `transfer.completed`.
#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct TransferData {
    pub id: String,
    pub bytes_total: i64,
    pub bytes_done: i64,
    /// `in` or `out` (device group).
    #[serde(deserialize_with = "text")]
    pub direction: String,
    /// The other device (device group).
    #[serde(deserialize_with = "text")]
    pub device_id: String,
    /// The file or folder name (device group).
    #[serde(deserialize_with = "text")]
    pub name: String,
}

/// Payload of `transfer.failed`.
#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct TransferFailedData {
    pub id: String,
    pub state: String,
    pub reason: String,
}

/// Payload of `transfer.source`.
#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct TransferSourceData {
    pub id: String,
    pub device_id: String,
    pub state: String,
    pub reason: String,
}

/// `peers.Status` from `v1.peers.list`, `v1.peer.role`, `v1.peer.set` and `v1.pair.accept`.
#[derive(Debug, Clone, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct PeerStatus {
    #[serde(deserialize_with = "text")]
    pub device_id: String,
    #[serde(deserialize_with = "text")]
    pub name: String,
    #[serde(deserialize_with = "text")]
    pub role: String,
    #[serde(deserialize_with = "text")]
    pub state: String,
    #[serde(deserialize_with = "text")]
    pub transport: String,
}

impl PeerStatus {
    /// Connected directly (LAN or WAN) or through a relay.
    pub fn online(&self) -> bool {
        matches!(
            self.state.as_str(),
            "connected-lan" | "connected-wan" | "relayed"
        )
    }
}

/// `pairing.Info` from `v1.pair.start`.
#[derive(Debug, Clone, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct PairInfo {
    #[serde(deserialize_with = "text")]
    pub session_id: String,
    #[serde(deserialize_with = "text")]
    pub mode: String,
    #[serde(deserialize_with = "text")]
    pub code: String,
    #[serde(deserialize_with = "text")]
    pub uri: String,
    #[serde(deserialize_with = "text")]
    pub expires_at: String,
}

/// Payload of `peer.connected` and `peer.disconnected`.
#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct PeerEventData {
    #[serde(deserialize_with = "text")]
    pub device_id: String,
}

/// Payload of `pair.succeeded` and `pair.failed`.
#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct PairEventData {
    #[serde(deserialize_with = "text")]
    pub session_id: String,
    #[serde(deserialize_with = "text")]
    pub device_id: String,
    #[serde(deserialize_with = "text")]
    pub name: String,
    #[serde(deserialize_with = "text")]
    pub reason: String,
    #[serde(rename = "final")]
    pub final_: bool,
}

/// A `v1.event` notification.
#[derive(Debug, Clone)]
pub struct Event {
    pub kind: String,
    pub data: Value,
}

impl Event {
    /// Reads `{"method":"v1.event","params":{type,data}}`.
    pub fn from_message(message: &Value) -> Option<Event> {
        if message.get("method")?.as_str()? != "v1.event" {
            return None;
        }
        let params = message.get("params")?;
        Some(Event {
            kind: params.get("type")?.as_str()?.to_owned(),
            data: params.get("data").cloned().unwrap_or(Value::Null),
        })
    }

    pub fn transfer(&self) -> Option<TransferData> {
        serde_json::from_value(self.data.clone()).ok()
    }
    pub fn failed(&self) -> Option<TransferFailedData> {
        serde_json::from_value(self.data.clone()).ok()
    }
    pub fn source(&self) -> Option<TransferSourceData> {
        serde_json::from_value(self.data.clone()).ok()
    }
    pub fn peer(&self) -> Option<PeerEventData> {
        serde_json::from_value(self.data.clone()).ok()
    }
    pub fn pair(&self) -> Option<PairEventData> {
        serde_json::from_value(self.data.clone()).ok()
    }
}
