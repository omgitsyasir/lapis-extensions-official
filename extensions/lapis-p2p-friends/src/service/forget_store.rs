//! The held back forgets on disk: `<data dir>/friends/forget-pending.json`,
//! `{"v":1,"peers":[{"deviceId","waitFor":[message id]}]}`.
//!
//! The file is replaced whole, never edited. A file that cannot be understood is renamed
//! `*.corrupt` and the sidecar starts with no records. A record only says which peer to look
//! at again: the removal itself is always the role check of `forget.rs`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use lapis_p2p::group::fsx;
use serde::{Deserialize, Serialize};

use crate::channel::PeerId;

/// The peers to remove, each with the message ids it waits for.
pub type Deferred = BTreeMap<PeerId, BTreeSet<String>>;

/// The largest file that is read, and so the largest that is written.
pub const MAX_STORE_BYTES: u64 = 1024 * 1024;
const VERSION: u64 = 1;
/// The longest message id that is read back.
const MAX_ID_BYTES: usize = 128;

#[derive(Serialize, Deserialize)]
struct Stored {
    v: u64,
    peers: Vec<Entry>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    device_id: String,
    wait_for: Vec<String>,
}

/// Why the records were not written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SaveError {
    #[error("the records are over 1 MiB")]
    TooLarge,
    #[error("the file could not be written")]
    Io,
}

/// Where the records live under the extension's data directory.
pub fn path(data_dir: &Path) -> PathBuf {
    data_dir.join("friends").join("forget-pending.json")
}

pub fn save(data_dir: &Path, deferred: &Deferred) -> Result<(), SaveError> {
    let stored = Stored {
        v: VERSION,
        peers: deferred
            .iter()
            .map(|(peer, ids)| Entry {
                device_id: peer.as_str().to_owned(),
                wait_for: ids.iter().cloned().collect(),
            })
            .collect(),
    };
    let bytes = serde_json::to_vec(&stored).map_err(|_| SaveError::Io)?;
    if bytes.len() as u64 > MAX_STORE_BYTES {
        return Err(SaveError::TooLarge);
    }
    let tmp = data_dir.join("friends").join("tmp");
    fsx::replace_atomic(&tmp, &path(data_dir), &bytes).map_err(|_| SaveError::Io)
}

/// The records of `data_dir`; none when there is no file or it is not usable.
pub fn load(data_dir: &Path, log: &dyn Fn(&str)) -> Deferred {
    let file = path(data_dir);
    let size = match std::fs::metadata(&file) {
        Ok(found) => found.len(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Deferred::new(),
        Err(e) => {
            log(&format!(
                "the held back forgets were not read: {}",
                e.kind()
            ));
            return Deferred::new();
        }
    };
    if size > MAX_STORE_BYTES {
        set_aside(&file, log);
        return Deferred::new();
    }
    let Ok(bytes) = fsx::read_capped(&file, MAX_STORE_BYTES) else {
        log("the held back forgets were not read");
        return Deferred::new();
    };
    match serde_json::from_slice::<Stored>(&bytes) {
        Ok(stored) if stored.v == VERSION => records(stored, log),
        _ => {
            set_aside(&file, log);
            Deferred::new()
        }
    }
}

/// Entries without a device id or without a message id to wait for are not ours: dropped.
fn records(stored: Stored, log: &dyn Fn(&str)) -> Deferred {
    let mut deferred = Deferred::new();
    let mut dropped = false;
    for entry in stored.peers {
        let total = entry.wait_for.len();
        let ids: BTreeSet<String> = entry
            .wait_for
            .into_iter()
            .filter(|id| !id.is_empty() && id.len() <= MAX_ID_BYTES)
            .collect();
        dropped |= ids.len() < total;
        match PeerId::parse(&entry.device_id) {
            Some(peer) if !ids.is_empty() => deferred.entry(peer).or_default().extend(ids),
            _ => dropped = true,
        }
    }
    if dropped {
        log("invalid ids in the held back forgets were dropped");
    }
    deferred
}

fn set_aside(file: &Path, log: &dyn Fn(&str)) {
    let mut aside = file.as_os_str().to_owned();
    aside.push(".corrupt");
    let kept = std::fs::rename(file, PathBuf::from(aside)).is_ok();
    let what = if kept { "set aside" } else { "ignored" };
    log(&format!(
        "the held back forgets are not usable and were {what}; none is pending now"
    ));
}
