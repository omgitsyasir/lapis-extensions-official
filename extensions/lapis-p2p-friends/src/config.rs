//! The extension config (`LAPIS_EXTENSION_CONFIG`, written by the engine): only
//! `daemon.controlAddress`, the lapis-p2p daemon's control socket (Unix) or named pipe
//! (Windows), which the launcher sets.

use std::path::Path;

use serde_json::Value;

/// The largest config file read.
pub const MAX_CONFIG_BYTES: u64 = 64 * 1024;
/// The longest address.
pub const MAX_ADDRESS_BYTES: usize = 1024;

const PIPE_PREFIX: &str = "\\\\.\\pipe\\";

/// Whether `address` is a usable control address on this kind of platform.
pub fn address_ok(address: &str, windows: bool) -> bool {
    if address.is_empty() || address.len() > MAX_ADDRESS_BYTES || address.contains('\0') {
        return false;
    }
    if windows {
        address.starts_with(PIPE_PREFIX) && address.len() > PIPE_PREFIX.len()
    } else {
        address.starts_with('/')
    }
}

/// The control address in config `text`, or why there is none (for people).
pub fn address_from(text: &str, windows: bool) -> Result<String, String> {
    let config: Value = serde_json::from_str(text)
        .map_err(|_| "the extension config is not valid JSON".to_owned())?;
    let Some(address) = config.pointer("/daemon/controlAddress") else {
        return Err("daemon.controlAddress is not set; the launcher sets it".to_owned());
    };
    match address.as_str() {
        Some(a) if address_ok(a, windows) => Ok(a.to_owned()),
        _ if windows => Err("daemon.controlAddress must be a named pipe (\\\\.\\pipe\\...)".into()),
        _ => Err("daemon.controlAddress must be an absolute socket path".to_owned()),
    }
}

/// Reads the config file at `path` (`None`: the variable was not set).
pub fn daemon_address(path: Option<&Path>) -> Result<String, String> {
    let Some(path) = path else {
        return Err("LAPIS_EXTENSION_CONFIG is not set".to_owned());
    };
    let too_big = std::fs::metadata(path).is_ok_and(|m| m.len() > MAX_CONFIG_BYTES);
    if too_big {
        return Err("the extension config is over 64 KiB".to_owned());
    }
    match std::fs::read_to_string(path) {
        Ok(text) => address_from(&text, cfg!(windows)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            Err("daemon.controlAddress is not set; the launcher sets it".to_owned())
        }
        Err(e) => Err(format!("the extension config cannot be read: {e}")),
    }
}
