//! Share `lapis-sync` in the daemon config: registered, and kept closed, without touching
//! other shares.
//!
//! The daemon serves a share to every `full` or `admin` peer, and also to any peer the
//! entry's `allow` lists, or to every trusted peer with `allowAllTrusted`. Members are
//! `full` or `admin`, so ours must have neither: it is checked at open and before anything
//! is published, sent or pulled.

use std::path::Path;

use serde_json::{json, Value};

use super::ids::valid_share_name;
use super::store::GroupStore;
use super::{GroupError, GroupErrorCode, Result, SHARE_NAME};
use crate::daemon::api::{config_get, config_set};
use crate::daemon::{Daemon, RpcError};

/// The `status` note of a repair.
pub(crate) const REPAIRED_NOTE: &str =
    "share lapis-sync was open to other peers (allow or allowAllTrusted) and was closed";

/// What `register` did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Registered {
    Created,
    Existing,
    /// The entry was open to peers that are not members, and was closed.
    Repaired,
}

/// One share named `lapis-sync`, where it is in `shares`.
struct Entry {
    index: usize,
    path: String,
    closed: bool,
}

/// No `allow` entry and no `allowAllTrusted`; anything unreadable counts as open.
fn closed(share: &Value) -> bool {
    let no_allow = match share.get("allow") {
        None | Some(Value::Null) => true,
        Some(Value::Array(allow)) => allow.is_empty(),
        Some(_) => false,
    };
    no_allow
        && matches!(
            share.get("allowAllTrusted"),
            None | Some(Value::Null | Value::Bool(false))
        )
}

/// Every share named `lapis-sync`.
fn ours(d: &dyn Daemon) -> Result<Vec<Entry>> {
    let shares = config_get(d, Some("shares"))?;
    let Value::Array(shares) = shares else {
        return Err(GroupError::config(
            "the daemon config `shares` is not a list",
        ));
    };
    Ok(shares
        .iter()
        .enumerate()
        .filter(|(_, s)| s.get("name").and_then(Value::as_str) == Some(SHARE_NAME))
        .map(|(index, s)| Entry {
            index,
            path: s
                .get("path")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            closed: closed(s),
        })
        .collect())
}

/// The only entry of our name, when it has our path.
fn settled<'a>(found: &'a [Entry], root: &str) -> Result<&'a Entry> {
    match found {
        [entry] if entry.path == root => Ok(entry),
        _ => Err(GroupError::config(format!(
            "share {SHARE_NAME} points somewhere else ({:?})",
            found.iter().map(|e| e.path.as_str()).collect::<Vec<_>>()
        ))),
    }
}

/// Writes only the two access fields of `shares.<index>`. The daemon (v0.1.0) addresses a
/// share by index only, so a concurrent writer may shift another share there first; both
/// values are the narrowest there are, so that can only take access away.
fn close(d: &dyn Daemon, index: usize) -> Option<RpcError> {
    let mut failed = None;
    for (field, value) in [("allowAllTrusted", json!(false)), ("allow", json!([]))] {
        if let Err(e) = config_set(d, &format!("shares.{index}.{field}"), &value) {
            failed = Some(e);
        }
    }
    failed
}

/// Makes sure share `lapis-sync` exists with path `share_root` (absolute) and is closed.
/// Writes the config only when the share is missing or open; a share of that name with
/// another path, or one that stays open, is `group.config`.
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
    let mut done = Registered::Existing;
    let mut found = ours(d)?;
    if found.is_empty() {
        let value = json!({"name": SHARE_NAME, "path": root, "allow": []});
        match config_set(d, "shares.-", &value) {
            Ok(()) => {}
            // A concurrent writer may have added it first: accept it when it is ours.
            Err(RpcError::Rpc { code: -32602, .. }) => {}
            Err(e) => return Err(e.into()),
        }
        done = Registered::Created;
        found = ours(d)?;
    }
    let entry = settled(&found, &root)?;
    if entry.closed {
        return Ok(done);
    }
    let failed = close(d, entry.index);
    // Trust only what the daemon now holds.
    if !settled(&ours(d)?, &root)?.closed {
        let why = failed.map(|e| format!(" ({e})")).unwrap_or_default();
        return Err(GroupError::config(format!(
            "share {SHARE_NAME} is open to other peers and could not be closed{why}; clear its \
             allow list and allowAllTrusted in the daemon config"
        )));
    }
    Ok(Registered::Repaired)
}

impl GroupStore {
    /// Checks the share again (see [`register`]). On an error nothing may be published,
    /// sent or pulled; a daemon that is down is not kept as the store's problem.
    pub(crate) fn guard_share(&mut self) -> Result<()> {
        match register(&*self.daemon, &self.dirs.share()) {
            Ok(done) => {
                if done == Registered::Repaired {
                    self.note_once(REPAIRED_NOTE.to_owned());
                }
                Ok(())
            }
            Err(e) => {
                if e.code != GroupErrorCode::DaemonUnavailable {
                    self.last_error = Some(e.clone());
                }
                Err(e)
            }
        }
    }

    /// The guard before writing into the share. `false`: the daemon is down, so nobody can
    /// pull; publish locally and send nothing.
    pub(crate) fn guard_publish(&mut self) -> Result<bool> {
        match self.guard_share() {
            Ok(()) => Ok(true),
            Err(e) if e.code == GroupErrorCode::DaemonUnavailable => Ok(false),
            Err(e) => Err(e),
        }
    }
}
