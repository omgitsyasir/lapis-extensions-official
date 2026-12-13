//! Listing, matching and starting pulls (DESIGN section 7, steps 3 and 4).

use std::path::Path;

use serde_json::{json, Value};

use super::{lost, Session, Stop};
use crate::daemon::{RpcError, TransferStatus};
use crate::error::AcquireError;
use crate::failure::classify;
use std::io::Write;

impl<W: Write> Session<'_, W> {
    pub(super) fn list(&self) -> Result<Vec<TransferStatus>, RpcError> {
        let value = self.daemon.call("v1.transfer.list", json!({}))?;
        let items = match &value {
            Value::Object(o) => o.get("transfers").cloned().unwrap_or(Value::Null),
            other => other.clone(),
        };
        let Value::Array(items) = items else {
            return Ok(Vec::new());
        };
        Ok(items
            .into_iter()
            .filter_map(|v| serde_json::from_value(v).ok())
            .collect())
    }

    pub(super) fn ours(&self, status: &TransferStatus) -> bool {
        status.peer == self.state.peer
            && status.share.as_deref() == Some(self.state.share.as_str())
            && status
                .directory
                .as_deref()
                .is_some_and(|d| Path::new(d) == Path::new(&self.receive_dir()))
    }

    pub(super) fn pull(&mut self) -> Result<TransferStatus, Stop> {
        let directory = self.receive_dir();
        std::fs::create_dir_all(&directory)
            .map_err(|e| AcquireError::disk(format!("{directory}: {e}")))?;
        let params = json!({"peer": self.state.peer, "share": self.state.share,
            "directory": directory, "autoSources": true});
        let value = match self.daemon.call("v1.transfer.pull", params) {
            Ok(v) => v,
            Err(RpcError::Rpc { message, .. }) => {
                return Err(classify("failed", &message, false).into())
            }
            Err(e) => return Err(lost(&e).into()),
        };
        let status: TransferStatus = serde_json::from_value(value)
            .map_err(|e| AcquireError::transfer_failed(format!("unreadable pull answer: {e}")))?;
        if status.id.is_empty() {
            return Err(AcquireError::transfer_failed("the daemon returned no transfer id").into());
        }
        self.pulls += 1;
        self.state.transfer_id = Some(status.id.clone());
        self.save()?;
        Ok(status)
    }

    /// Attaches to the saved transfer or starts a pull; returns its status.
    pub(super) fn start(&mut self) -> Result<TransferStatus, Stop> {
        if let Some(id) = self.state.transfer_id.clone() {
            let found = self
                .list()
                .map_err(|e| lost(&e))?
                .into_iter()
                .find(|s| s.id == id && self.ours(s));
            if let Some(status) = found {
                if matches!(
                    status.state.as_str(),
                    "requested" | "offered" | "pending" | "active" | "waiting" | "completed"
                ) {
                    return Ok(status);
                }
            }
        }
        self.pull()
    }
}
