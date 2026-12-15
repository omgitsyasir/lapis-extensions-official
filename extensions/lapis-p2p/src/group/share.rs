//! Registering the `lapis-sync` share in the daemon config without touching other shares.

use std::path::Path;

use serde_json::{json, Value};

use super::ids::valid_share_name;
use super::{GroupError, Result, SHARE_NAME};
use crate::daemon::api::{config_get, config_set};
use crate::daemon::{Daemon, RpcError};

/// What `register` did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Registered {
    Created,
    Existing,
}

/// The paths of every share named `lapis-sync`.
fn ours(d: &dyn Daemon) -> Result<Vec<String>> {
    let shares = config_get(d, Some("shares"))?;
    let Value::Array(shares) = shares else {
        return Err(GroupError::config(
            "the daemon config `shares` is not a list",
        ));
    };
    Ok(shares
        .iter()
        .filter(|s| s.get("name").and_then(Value::as_str) == Some(SHARE_NAME))
        .map(|s| {
            s.get("path")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        })
        .collect())
}

fn settled(paths: &[String], root: &str) -> Result<()> {
    if paths.len() == 1 && paths[0] == root {
        Ok(())
    } else {
        Err(GroupError::config(format!(
            "share {SHARE_NAME} points somewhere else ({paths:?})"
        )))
    }
}

/// Makes sure share `lapis-sync` exists with path `share_root` (absolute). Writes the config
/// only when the share is missing; a share of that name with another path is `group.config`.
pub fn register(d: &dyn Daemon, share_root: &Path) -> Result<Registered> {
    if !valid_share_name(SHARE_NAME) {
        return Err(GroupError::config("invalid share name"));
    }
    let root = match share_root.to_str() {
        Some(root) if share_root.is_absolute() => root.to_owned(),
        _ => {
            return Err(GroupError::bad_request(format!(
                "share root must be an absolute UTF-8 path: {}",
                share_root.display()
            )))
        }
    };
    let found = ours(d)?;
    if !found.is_empty() {
        settled(&found, &root)?;
        return Ok(Registered::Existing);
    }
    let value = json!({"name": SHARE_NAME, "path": root, "allow": []});
    match config_set(d, "shares.-", &value) {
        Ok(()) => {}
        // A concurrent writer may have added it first: accept it when it is ours.
        Err(RpcError::Rpc { code: -32602, .. }) => {}
        Err(e) => return Err(e.into()),
    }
    settled(&ours(d)?, &root)?;
    Ok(Registered::Created)
}
