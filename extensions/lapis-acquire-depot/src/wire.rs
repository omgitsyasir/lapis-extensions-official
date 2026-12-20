//! The sidecar wire: JSON-RPC 2.0, one object per line. `acquire` in, `progress`/`log`/
//! `driverState` notifications and one response out.

use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::actions::Action;
use crate::error::DepotError;

/// The protocol version the host speaks (the sidecar serves v1; additive fields are optional).
pub const PROTOCOL_VERSION: u32 = 1;
pub const CAPABILITY: &str = "acquisition:depot";
/// The methods this sidecar serves; `just docs-check` reads this list.
#[allow(dead_code)]
const METHODS: &[&str] = &["acquire"];
const MAX_LOG_LINE: usize = 7000;
const RPC_FAILED: i64 = -32000;

fn default_attempt() -> u32 {
    1
}

/// A parsed `acquire` request line.
#[derive(Debug, Clone)]
pub struct AcquireRequest {
    pub id: Value,
    pub params: AcquireParams,
}

/// `acquire` params. The delta/selection fields are the additive v1.1 proposal: absent or
/// ignored by older hosts and older sidecars alike.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcquireParams {
    pub protocol_version: u32,
    #[serde(default)]
    pub capability: String,
    pub job_id: String,
    pub canonical_id: String,
    #[serde(default)]
    pub title: String,
    pub staging_dir: PathBuf,
    #[serde(default)]
    pub data_dir: Option<PathBuf>,
    #[serde(default)]
    pub driver_state: Option<String>,
    #[serde(default = "default_attempt")]
    pub attempt: u32,
    /// `full` or `delta`; defaults to `delta` when an existing install is supplied.
    #[serde(default)]
    pub mode: Option<String>,
    /// Read-only path of the current install when updating an installed game.
    #[serde(default)]
    pub existing_install_dir: Option<PathBuf>,
    #[serde(default)]
    pub installed_version: Option<InstalledVersion>,
    #[serde(default)]
    pub selection: Option<Selection>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InstalledVersion {
    #[serde(default)]
    pub build_id: Option<String>,
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default)]
    pub depots: Vec<DepotVersion>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DepotVersion {
    pub depot_id: String,
    #[serde(default)]
    pub manifest_id: Option<String>,
}

/// Per-job overrides that take precedence over the extension-wide config.
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Selection {
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default)]
    pub os: Option<String>,
    #[serde(default)]
    pub osarch: Option<String>,
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    pub include_dlc: Option<bool>,
    #[serde(default)]
    pub dlc_ids: Vec<String>,
    #[serde(default)]
    pub depot_ids: Vec<String>,
}

impl AcquireParams {
    /// The Steam app id of `steam:<appId>`.
    pub fn steam_app_id(&self) -> Result<u32, DepotError> {
        let raw = self
            .canonical_id
            .trim()
            .strip_prefix("steam:")
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .ok_or_else(|| {
                DepotError::new(
                    "depot.unsupported-id",
                    "only steam:<appId> games are supported",
                    false,
                )
            })?;
        let parsed = raw.parse::<u32>().map_err(|_| {
            DepotError::new(
                "depot.invalid-appid",
                format!("invalid steam app id: {raw}"),
                false,
            )
        })?;
        if parsed == 0 {
            return Err(DepotError::new(
                "depot.invalid-appid",
                format!("invalid steam app id: {raw}"),
                false,
            ));
        }
        Ok(parsed)
    }

    pub fn installed_depots(&self) -> Vec<(u32, String)> {
        self.installed_version
            .as_ref()
            .map(|version| {
                version
                    .depots
                    .iter()
                    .filter_map(|depot| {
                        let id = depot.depot_id.trim().parse::<u32>().ok()?;
                        let manifest = depot.manifest_id.as_deref()?.trim();
                        (!manifest.is_empty()).then(|| (id, manifest.to_owned()))
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// A cloneable line writer shared by the acquire task and the keepalive.
#[derive(Clone)]
pub struct Wire {
    out: Arc<Mutex<Box<dyn Write + Send>>>,
}

impl Wire {
    pub fn new(out: Box<dyn Write + Send>) -> Self {
        Self {
            out: Arc::new(Mutex::new(out)),
        }
    }

    /// Writes the protocol to this process's stdout.
    pub fn stdout() -> Self {
        Self::new(Box::new(std::io::stdout()))
    }

    fn send(&self, value: &Value) {
        let Ok(mut out) = self.out.lock() else {
            return;
        };
        if serde_json::to_writer(&mut *out, value).is_ok() {
            let _ = out.write_all(b"\n");
            let _ = out.flush();
        }
    }

    pub fn log(&self, line: impl AsRef<str>) {
        let raw = line.as_ref().trim();
        if raw.is_empty() {
            return;
        }
        let mut end = raw.len().min(MAX_LOG_LINE);
        while end > 0 && !raw.is_char_boundary(end) {
            end -= 1;
        }
        self.send(&json!({
            "jsonrpc": "2.0",
            "method": "log",
            "params": { "line": &raw[..end] },
        }));
    }

    pub fn progress(
        &self,
        bytes_done: u64,
        bytes_total: Option<u64>,
        bytes_per_second: Option<f64>,
    ) {
        let mut params = Map::new();
        params.insert("bytesDone".into(), json!(bytes_done));
        if let Some(total) = bytes_total.filter(|total| *total > 0) {
            params.insert("bytesTotal".into(), json!(total));
        }
        if let Some(rate) = bytes_per_second.filter(|rate| rate.is_finite() && *rate > 0.0) {
            params.insert("bytesPerSecond".into(), json!(rate));
        }
        self.send(&json!({
            "jsonrpc": "2.0",
            "method": "progress",
            "params": Value::Object(params),
        }));
    }

    pub fn driver_state(&self, state: impl Into<String>) {
        self.send(&json!({
            "jsonrpc": "2.0",
            "method": "driverState",
            "params": { "state": state.into() },
        }));
    }

    pub fn reply_result(&self, id: &Value, content: &AcquireResultContent) {
        self.send(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": { "content": content },
        }));
    }

    pub fn reply_error(&self, id: &Value, rpc_code: i64, error: &DepotError) {
        let mut data = Map::new();
        data.insert("code".into(), json!(error.code));
        data.insert("retryable".into(), json!(error.retryable));
        if let Some(action) = &error.action {
            data.insert("action".into(), json!(action));
        }
        self.send(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": rpc_code, "message": error.message, "data": Value::Object(data) },
        }));
    }
}

/// What comes with the delivered files: the build and its depots, and how to start the game.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AcquireResultContent {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<VersionPayload>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<Action>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionPayload {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub build_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub depots: Vec<DepotRef>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DepotRef {
    pub depot_id: String,
    pub manifest_id: String,
}

/// A line that should get an error response: its JSON-RPC id (when known) and the error.
#[derive(Debug, Clone)]
pub struct RequestFailure {
    pub id: Value,
    pub rpc_code: i64,
    pub error: DepotError,
}

/// Parses the first stdin line. `Err` carries the response to write back.
pub fn parse_request(line: &[u8]) -> Result<AcquireRequest, RequestFailure> {
    let value: Value = serde_json::from_slice(line).map_err(|_| RequestFailure {
        id: Value::Null,
        rpc_code: -32700,
        error: DepotError::new("depot.bad-request", "invalid JSON request", false),
    })?;
    let id = value.get("id").cloned().unwrap_or(Value::Null);
    let method = value.get("method").and_then(Value::as_str);
    if method != Some("acquire") {
        return Err(RequestFailure {
            id,
            rpc_code: -32601,
            error: DepotError::new("depot.unknown-method", "method not found", false),
        });
    }
    let params: AcquireParams = serde_json::from_value(
        value.get("params").cloned().unwrap_or(Value::Null),
    )
    .map_err(|err| RequestFailure {
        id: id.clone(),
        rpc_code: -32602,
        error: DepotError::new(
            "depot.bad-params",
            format!("invalid acquire params: {err}"),
            false,
        ),
    })?;
    if params.protocol_version < 1 {
        return Err(RequestFailure {
            id,
            rpc_code: -32602,
            error: DepotError::new("depot.bad-params", "unsupported protocol version", false),
        });
    }
    if let Err(error) = params.steam_app_id() {
        return Err(RequestFailure {
            id,
            rpc_code: -32602,
            error,
        });
    }
    Ok(AcquireRequest { id, params })
}

pub const FAILED_RPC_CODE: i64 = RPC_FAILED;

#[cfg(test)]
#[path = "wire_tests.rs"]
mod tests;
