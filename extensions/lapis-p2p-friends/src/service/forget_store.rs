//! The unfinished forgets on disk: `<data dir>/friends/forget-pending.json`,
//! `{"v":1,"peers":[{"deviceId"}]}`.
//!
//! The file is replaced whole, never edited. Members an older version wrote besides these are
//! ignored. A file that cannot be understood is renamed `*.corrupt` and the sidecar starts with
//! no records. A record only says which peer to look at again: the removal itself is always
//! `AppChannel::remove_restricted_peer`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use lapis_p2p::group::fsx;
use serde::{Deserialize, Serialize};

use crate::channel::PeerId;

/// The peers to remove.
pub type Records = BTreeSet<PeerId>;

/// The largest file that is read.
pub const MAX_STORE_BYTES: u64 = 1024 * 1024;
/// The most records that are kept; they stay well under [`MAX_STORE_BYTES`].
pub const MAX_RECORDS: usize = 1024;
const VERSION: u64 = 1;

#[derive(Serialize, Deserialize)]
struct Stored {
    v: u64,
    peers: Vec<Entry>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    device_id: String,
}

/// Why the records were not written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SaveError {
    #[error("the file could not be written")]
    Io,
}

/// Where the records live under the extension's data directory.
pub fn path(data_dir: &Path) -> PathBuf {
    data_dir.join("friends").join("forget-pending.json")
}

pub fn save(data_dir: &Path, records: &Records) -> Result<(), SaveError> {
    let stored = Stored {
        v: VERSION,
        peers: records
            .iter()
            .map(|peer| Entry {
                device_id: peer.as_str().to_owned(),
            })
            .collect(),
    };
    let bytes = serde_json::to_vec(&stored).map_err(|_| SaveError::Io)?;
    let tmp = data_dir.join("friends").join("tmp");
    fsx::replace_atomic(&tmp, &path(data_dir), &bytes).map_err(|_| SaveError::Io)
}

/// The records of `data_dir`; none when there is no file or it is not usable.
pub fn load(data_dir: &Path, log: &dyn Fn(&str)) -> Records {
    let file = path(data_dir);
    let size = match std::fs::metadata(&file) {
        Ok(found) => found.len(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Records::new(),
        Err(e) => {
            log(&format!(
                "the unfinished forgets were not read: {}",
                e.kind()
            ));
            return Records::new();
        }
    };
    if size > MAX_STORE_BYTES {
        set_aside(&file, log);
        return Records::new();
    }
    let Ok(bytes) = fsx::read_capped(&file, MAX_STORE_BYTES) else {
        log("the unfinished forgets were not read");
        return Records::new();
    };
    match serde_json::from_slice::<Stored>(&bytes) {
        Ok(stored) if stored.v == VERSION => capped(records(stored, log), log),
        _ => {
            set_aside(&file, log);
            Records::new()
        }
    }
}

/// Entries without a usable device id are not ours: dropped.
fn records(stored: Stored, log: &dyn Fn(&str)) -> Records {
    let total = stored.peers.len();
    let peers = stored.peers.iter();
    let valid: Vec<PeerId> = peers.filter_map(|e| PeerId::parse(&e.device_id)).collect();
    if valid.len() < total {
        log("invalid ids in the unfinished forgets were dropped");
    }
    valid.into_iter().collect()
}

/// At most [`MAX_RECORDS`], by id.
fn capped(records: Records, log: &dyn Fn(&str)) -> Records {
    let over = records.len().saturating_sub(MAX_RECORDS);
    if over == 0 {
        return records;
    }
    log(&format!(
        "{over} unfinished forget(s) over the limit were not loaded; those peers stay trusted until core asks again"
    ));
    records.into_iter().take(MAX_RECORDS).collect()
}

fn set_aside(file: &Path, log: &dyn Fn(&str)) {
    let mut aside = file.as_os_str().to_owned();
    aside.push(".corrupt");
    let kept = std::fs::rename(file, PathBuf::from(aside)).is_ok();
    let what = if kept { "set aside" } else { "ignored" };
    log(&format!(
        "the unfinished forgets are not usable and were {what}; none is pending now"
    ));
}
