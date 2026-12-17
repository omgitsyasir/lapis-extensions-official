//! Share `lapis-sync` in the daemon config: registered, and kept closed, without touching
//! other shares. Another open share over its folder is refused, never changed.
//!
//! The daemon serves a share to every `full` or `admin` peer, and also to any peer the
//! entry's `allow` lists, or to every trusted peer with `allowAllTrusted`. Members are
//! `full` or `admin`, so ours must have neither, and no other share that has one may reach
//! its folder: both are checked at open and before anything is published, sent or pulled.

use std::path::{Component, Path, PathBuf, Prefix};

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

/// Every share of the daemon config.
fn all_shares(d: &dyn Daemon) -> Result<Vec<Value>> {
    match config_get(d, Some("shares"))? {
        Value::Array(shares) => Ok(shares),
        _ => Err(GroupError::config(
            "the daemon config `shares` is not a list",
        )),
    }
}

fn is_ours(share: &Value) -> bool {
    share.get("name").and_then(Value::as_str) == Some(SHARE_NAME)
}

/// Every share named `lapis-sync`.
fn ours(shares: &[Value]) -> Vec<Entry> {
    shares
        .iter()
        .enumerate()
        .filter(|(_, s)| is_ours(s))
        .map(|(index, s)| Entry {
            index,
            path: s
                .get("path")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            closed: closed(s),
        })
        .collect()
}

/// `path` as the system resolves it; what does not exist yet follows its nearest real parent.
fn resolve(path: &Path) -> PathBuf {
    if let Ok(real) = path.canonicalize() {
        return real;
    }
    let (Some(parent), Some(last)) = (path.parent(), path.components().next_back()) else {
        return path.to_path_buf();
    };
    let mut out = resolve(parent);
    match last {
        Component::ParentDir => drop(out.pop()),
        Component::CurDir => {}
        other => out.push(other),
    }
    out
}

/// `path` with `.` and `..` removed by name alone, as the daemon does before it serves a
/// file below a share.
fn clean(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => drop(out.pop()),
            Component::CurDir => {}
            other => out.push(other),
        }
    }
    out
}

/// Comparable components: one spelling of a Windows drive or server, and no letter case
/// where the file system usually has none.
fn parts(path: &Path) -> Vec<String> {
    let text = |part: Component| match part {
        Component::Prefix(prefix) => match prefix.kind() {
            Prefix::Disk(d) | Prefix::VerbatimDisk(d) => format!("{}:", char::from(d)),
            Prefix::UNC(host, share) | Prefix::VerbatimUNC(host, share) => {
                let (host, share) = (host.to_string_lossy(), share.to_string_lossy());
                format!(r"\\{host}\{share}")
            }
            _ => part.as_os_str().to_string_lossy().into_owned(),
        },
        _ => part.as_os_str().to_string_lossy().into_owned(),
    };
    let fold = cfg!(any(windows, target_os = "macos"));
    path.components()
        .map(|part| {
            let part = text(part);
            if fold {
                part.to_lowercase()
            } else {
                part
            }
        })
        .collect()
}

/// Whether one folder is the other or lies inside it, with links followed both before and
/// after `..` is removed.
fn overlaps(a: &Path, b: &Path) -> bool {
    let forms = |path: &Path| [parts(&resolve(path)), parts(&resolve(&clean(path)))];
    let (a, b) = (forms(a), forms(b));
    a.iter()
        .any(|a| b.iter().any(|b| a.starts_with(b) || b.starts_with(a)))
}

/// No open share of another name may reach our folder. The daemon serves only shares with
/// an absolute path.
fn uncovered(shares: &[Value], root: &Path) -> Result<()> {
    for share in shares.iter().filter(|s| !is_ours(s) && !closed(s)) {
        let Some(path) = share.get("path").and_then(Value::as_str) else {
            continue;
        };
        if Path::new(path).is_absolute() && overlaps(Path::new(path), root) {
            let name = share
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default();
            return Err(GroupError::config(format!(
                "share {name:?} ({path:?}) is open to other peers and covers, or lies inside, \
                 the {SHARE_NAME} folder; clear its allow list and allowAllTrusted, or move it, \
                 in the daemon config"
            )));
        }
    }
    Ok(())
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
/// another path, one that stays open, or another open share over the folder is
/// `group.config`.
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
    let mut shares = all_shares(d)?;
    if ours(&shares).is_empty() {
        let value = json!({"name": SHARE_NAME, "path": root, "allow": []});
        match config_set(d, "shares.-", &value) {
            Ok(()) => {}
            // A concurrent writer may have added it first: accept it when it is ours.
            Err(RpcError::Rpc { code: -32602, .. }) => {}
            Err(e) => return Err(e.into()),
        }
        done = Registered::Created;
        shares = all_shares(d)?;
    }
    let found = ours(&shares);
    let entry = settled(&found, &root)?;
    if !entry.closed {
        let failed = close(d, entry.index);
        // Trust only what the daemon now holds.
        shares = all_shares(d)?;
        if !settled(&ours(&shares), &root)?.closed {
            let why = failed.map(|e| format!(" ({e})")).unwrap_or_default();
            return Err(GroupError::config(format!(
                "share {SHARE_NAME} is open to other peers and could not be closed{why}; clear \
                 its allow list and allowAllTrusted in the daemon config"
            )));
        }
        done = Registered::Repaired;
    }
    uncovered(&shares, share_root)?;
    Ok(done)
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
