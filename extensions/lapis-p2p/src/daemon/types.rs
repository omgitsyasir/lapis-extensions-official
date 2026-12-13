//! Daemon payloads the sidecar reads. Unknown members are ignored.

use serde::Deserialize;
use serde_json::Value;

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
}
