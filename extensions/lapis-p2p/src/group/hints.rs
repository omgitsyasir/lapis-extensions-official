//! Push hints: after a push, a tiny file `lapis-sync-<selfId>-<seq>.json` is sent to each
//! online member. The receiving daemon auto-accepts it (members are `full`) into its
//! `transfer.directory`, which works as a durable mailbox that every pass scans.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::fsx::{place_new, remove_quiet};
use super::ids::{hint_name, parse_hint_name};
use super::layout::{to_bytes, GroupDirs, Hint};
use super::Result;
use crate::daemon::api_transfer::transfer_send;
use crate::daemon::Daemon;

/// The hint being sent to one member.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InFlight {
    pub seq: u64,
    pub transfer_id: String,
}

/// What one member was told.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HintState {
    #[serde(default)]
    pub delivered_seq: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_flight: Option<InFlight>,
}

/// Outgoing hint state per member (persisted inside `outbox.json`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct HintBook {
    pub peers: BTreeMap<String, HintState>,
}

impl HintBook {
    /// Whether `peer` should get a hint for `head_seq` now: online, nothing in flight, and
    /// not yet told about this seq.
    pub fn due(&self, peer: &str, head_seq: u64, online: bool) -> bool {
        let state = self.peers.get(peer).cloned().unwrap_or_default();
        online && head_seq > 0 && state.in_flight.is_none() && state.delivered_seq < head_seq
    }

    /// Writes the hint file and sends it with `v1.transfer.send`.
    pub fn send(
        &mut self,
        d: &dyn Daemon,
        dirs: &GroupDirs,
        peer: &str,
        self_id: &str,
        seq: u64,
    ) -> Result<()> {
        let path = dirs.hints(peer).join(hint_name(self_id, seq));
        let hint = Hint {
            v: 1,
            device_id: self_id.to_owned(),
            seq,
        };
        place_new(&dirs.tmp(), &path, &to_bytes(&hint)?)?;
        match transfer_send(d, peer, &path) {
            Ok(status) => {
                self.peers.entry(peer.to_owned()).or_default().in_flight = Some(InFlight {
                    seq,
                    transfer_id: status.id,
                });
                Ok(())
            }
            Err(e) => {
                remove_quiet(&path);
                Err(e.into())
            }
        }
    }

    /// Handles the end of an outgoing transfer; `true` when it was one of our hints.
    pub fn on_outgoing(
        &mut self,
        dirs: &GroupDirs,
        self_id: &str,
        id: &str,
        completed: bool,
    ) -> bool {
        for (peer, state) in &mut self.peers {
            let Some(flight) = state.in_flight.clone().filter(|f| f.transfer_id == id) else {
                continue;
            };
            if completed {
                state.delivered_seq = state.delivered_seq.max(flight.seq);
            }
            state.in_flight = None;
            remove_quiet(&dirs.hints(peer).join(hint_name(self_id, flight.seq)));
            return true;
        }
        false
    }

    /// Forgets a removed member and its hint files.
    pub fn forget(&mut self, dirs: &GroupDirs, peer: &str) {
        self.peers.remove(peer);
        let _ = fs::remove_dir_all(dirs.hints(peer));
    }
}

/// A hint found in the mailbox.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub device_id: String,
    pub seq: u64,
    pub path: PathBuf,
}

/// Lists hint files of `members` in `dir`: regular files of at most `cap` bytes named
/// `lapis-sync-<deviceId>-<seq>.json`, looking at no more than `max_entries` entries. Other
/// files are left alone.
pub fn scan_mailbox(
    dir: &Path,
    members: &[String],
    cap: u64,
    max_entries: usize,
) -> Result<Vec<Found>> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.into()),
    };
    let mut found = Vec::new();
    for entry in entries.take(max_entries) {
        let entry = entry?;
        let Some((device_id, seq)) = entry.file_name().to_str().and_then(parse_hint_name) else {
            continue;
        };
        if !members.contains(&device_id) {
            continue;
        }
        let path = entry.path();
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_file() && meta.len() <= cap => {}
            _ => continue,
        }
        found.push(Found {
            device_id,
            seq,
            path,
        });
    }
    found.sort_by(|a, b| (&a.device_id, a.seq).cmp(&(&b.device_id, b.seq)));
    Ok(found)
}

/// The sender and seq of a hint named in a `transfer.completed` event.
pub fn name_from_event(name: &str) -> Option<(String, u64)> {
    parse_hint_name(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn due_rules() {
        let mut book = HintBook::default();
        assert!(book.due("P", 1, true));
        assert!(!book.due("P", 1, false));
        assert!(!book.due("P", 0, true));
        let state = book.peers.entry("P".into()).or_default();
        state.in_flight = Some(InFlight {
            seq: 1,
            transfer_id: "t".into(),
        });
        assert!(!book.due("P", 2, true));
        let root = tempfile::tempdir().unwrap();
        let dirs = GroupDirs::new(root.path());
        assert!(book.on_outgoing(&dirs, "S", "t", true));
        assert!(!book.on_outgoing(&dirs, "S", "t", true));
        assert_eq!(book.peers["P"].delivered_seq, 1);
        assert!(!book.due("P", 1, true) && book.due("P", 2, true));
    }

    #[test]
    fn mailbox_takes_member_hints_only() {
        let dir = tempfile::tempdir().unwrap();
        for name in [
            "lapis-sync-DEVA-AAAA-3.json",
            "lapis-sync-DEVC-CCCC-9.json",
            "notes.txt",
        ] {
            fs::write(dir.path().join(name), b"{}").unwrap();
        }
        fs::write(dir.path().join("lapis-sync-DEVA-AAAA-4.json"), [0u8; 10]).unwrap();
        let found = scan_mailbox(dir.path(), &["DEVA-AAAA".into()], 4, 100).unwrap();
        assert_eq!(found.len(), 1);
        assert!(scan_mailbox(dir.path(), &["DEVA-AAAA".into()], 4, 0)
            .unwrap()
            .is_empty());
        assert_eq!(
            (found[0].device_id.as_str(), found[0].seq),
            ("DEVA-AAAA", 3)
        );
        assert!(scan_mailbox(&dir.path().join("none"), &[], 4, 10)
            .unwrap()
            .is_empty());
    }
}
