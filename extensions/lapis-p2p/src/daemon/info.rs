//! `<dataDir>/daemon.json`, written by the host while the daemon runs (DESIGN section 4).

use std::fs;
use std::io::Read;
use std::path::PathBuf;

use serde::Deserialize;

use crate::error::AcquireError;

const MAX_INFO: u64 = 64 * 1024;

/// Where the daemon listens and who it is.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DaemonInfo {
    pub v: u32,
    pub control_address: String,
    pub device_id: String,
}

fn address_ok(address: &str) -> bool {
    if cfg!(windows) {
        address.starts_with("\\\\.\\pipe\\") && address.len() > 9
    } else {
        address.starts_with('/')
    }
}

/// Reads and checks `daemon.json`. `data_dir` empty falls back to `fallback_dir`
/// (the `LAPIS_EXTENSION_DATA_DIR` value).
pub fn read_info(data_dir: &str, fallback_dir: Option<&str>) -> Result<DaemonInfo, AcquireError> {
    let dir = if data_dir.is_empty() {
        fallback_dir.unwrap_or_default()
    } else {
        data_dir
    };
    let unavailable = |m: String| AcquireError::daemon_unavailable(m);
    if dir.is_empty() {
        return Err(unavailable("no data folder".to_owned()));
    }
    let path = PathBuf::from(dir).join("daemon.json");
    let file = fs::File::open(&path).map_err(|e| unavailable(format!("daemon.json: {e}")))?;
    let mut bytes = Vec::new();
    file.take(MAX_INFO + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| unavailable(format!("daemon.json: {e}")))?;
    if bytes.len() as u64 > MAX_INFO {
        return Err(unavailable("daemon.json is too large".to_owned()));
    }
    let info: DaemonInfo =
        serde_json::from_slice(&bytes).map_err(|e| unavailable(format!("daemon.json: {e}")))?;
    if info.v != 1 || info.device_id.is_empty() || !address_ok(&info.control_address) {
        return Err(unavailable("daemon.json is not usable".to_owned()));
    }
    Ok(info)
}
