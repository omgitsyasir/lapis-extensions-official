//! The unfinished forgets on disk: `<data dir>/friends/forget-pending.json`,
//! `{"v":1,"peers":[{"deviceId","cause","waitFor":[message id]}]}`.
//!
//! A record with message ids is a held back removal; one without is due and is retried. The
//! file is replaced whole, never edited. A file that cannot be understood is renamed
//! `*.corrupt` and the sidecar starts with no records. A record only says which peer to look
//! at again: the removal itself is always the role check of `forget_retry.rs`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use lapis_p2p::group::fsx;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::MAX_WAIT_IDS;
use crate::channel::PeerId;
use crate::contract::forget::Cause;

/// One forget that is not finished.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    pub cause: Cause,
    /// The queued messages the removal waits for; none means it is due now.
    pub wait_for: BTreeSet<String>,
}

impl Record {
    pub fn due(cause: Cause) -> Self {
        Self {
            cause,
            wait_for: BTreeSet::new(),
        }
    }

    pub fn is_deferred(&self) -> bool {
        !self.wait_for.is_empty()
    }
}

/// The peers to remove.
pub type Records = BTreeMap<PeerId, Record>;

/// The largest file that is read, and so the largest that is written.
pub const MAX_STORE_BYTES: u64 = 1024 * 1024;
/// The most records that are kept.
pub const MAX_RECORDS: usize = 1024;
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
    #[serde(default)]
    cause: Option<Value>,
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

pub fn save(data_dir: &Path, records: &Records) -> Result<(), SaveError> {
    let stored = Stored {
        v: VERSION,
        peers: records
            .iter()
            .map(|(peer, record)| Entry {
                device_id: peer.as_str().to_owned(),
                cause: Some(json!(record.cause)),
                wait_for: record.wait_for.iter().cloned().collect(),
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
pub fn load(data_dir: &Path, log: &dyn Fn(&str)) -> Records {
    let file = path(data_dir);
    let size = match std::fs::metadata(&file) {
        Ok(found) => found.len(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Records::new(),
        Err(e) => {
            log(&format!(
                "the held back forgets were not read: {}",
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
        log("the held back forgets were not read");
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

/// No cause is a removal; a cause this version does not know is taken for the stricter one.
fn cause_of(stored: Option<&Value>) -> Cause {
    match stored {
        Some(value) if value != &json!(Cause::Remove) => Cause::Block,
        _ => Cause::Remove,
    }
}

/// Entries without a device id are not ours: dropped, as are unusable message ids. A block
/// never waits, and neither does a record with more ids than are ever held back.
fn records(stored: Stored, log: &dyn Fn(&str)) -> Records {
    let mut records = Records::new();
    let mut dropped = false;
    for entry in stored.peers {
        let total = entry.wait_for.len();
        let ids: BTreeSet<String> = entry
            .wait_for
            .into_iter()
            .filter(|id| !id.is_empty() && id.len() <= MAX_ID_BYTES)
            .collect();
        dropped |= ids.len() < total;
        let Some(peer) = PeerId::parse(&entry.device_id) else {
            dropped = true;
            continue;
        };
        let cause = cause_of(entry.cause.as_ref());
        let record = records.entry(peer).or_insert_with(|| Record::due(cause));
        if cause == Cause::Block {
            record.cause = cause;
        }
        record.wait_for.extend(ids);
    }
    for record in records.values_mut() {
        if record.cause == Cause::Block || record.wait_for.len() > MAX_WAIT_IDS {
            record.wait_for.clear();
        }
    }
    if dropped {
        log("invalid ids in the held back forgets were dropped");
    }
    records
}

/// At most [`MAX_RECORDS`]: blocks first, then due removals, then held back ones, by id.
fn capped(records: Records, log: &dyn Fn(&str)) -> Records {
    let over = records.len().saturating_sub(MAX_RECORDS);
    if over == 0 {
        return records;
    }
    let mut ranked: Vec<(PeerId, Record)> = records.into_iter().collect();
    ranked.sort_by_key(|(_, record)| match record.cause {
        Cause::Block => 0,
        Cause::Remove => 1 + u8::from(record.is_deferred()),
    });
    ranked.truncate(MAX_RECORDS);
    log(&format!(
        "{over} held back forget(s) over the limit were not loaded; those peers stay trusted until core asks again"
    ));
    ranked.into_iter().collect()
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
