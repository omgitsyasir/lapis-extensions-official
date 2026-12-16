//! The bound instance (`<dataDir>/instance.json`, `{"v":1,"remoteId"}`) and `forget`.
//!
//! `forget` deletes local state only: members' folders (`peers/`), blob pull targets
//! (`blob-incoming/`), outgoing hints (`hints/` and the hint state in `outbox.json`), after
//! cancelling pulls in flight. It keeps `share/` and the rest of `outbox.json`, so seqs stay
//! monotonic for members that already pulled them, and the share stays registered.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::GroupRemote;
use crate::group::fsx::replace_atomic;
use crate::group::ids::valid_device_id;
use crate::group::layout::{to_bytes, GroupDirs};
use crate::group::outbox::Outbox;
use crate::group::{GroupStore, Result};

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct InstanceFile {
    v: u32,
    remote_id: String,
}

fn path(data_dir: &Path) -> PathBuf {
    data_dir.join("instance.json")
}

/// The bound remote id; a missing or unreadable file is none.
pub(crate) fn load(data_dir: &Path) -> Option<String> {
    let bytes = fs::read(path(data_dir)).ok()?;
    let file: InstanceFile = serde_json::from_slice(&bytes).ok()?;
    (file.v == 1 && !file.remote_id.is_empty()).then_some(file.remote_id)
}

pub(crate) fn save(data_dir: &Path, remote_id: &str) -> Result<()> {
    let file = InstanceFile {
        v: 1,
        remote_id: remote_id.to_owned(),
    };
    replace_atomic(data_dir, &path(data_dir), &to_bytes(&file)?)
}

pub(crate) fn remove(data_dir: &Path) {
    let _ = fs::remove_file(path(data_dir));
}

fn remove_dir(dir: &Path) {
    let _ = fs::remove_dir_all(dir);
}

impl GroupStore {
    /// Cancels every pull in flight and deletes members' local state and outgoing hints.
    pub(crate) fn forget_local(&mut self) -> Result<()> {
        let pending: Vec<(String, String)> = self
            .peers
            .iter()
            .flat_map(|(peer, rt)| {
                rt.state
                    .pending
                    .iter()
                    .map(|p| (peer.clone(), p.id.clone()))
            })
            .collect();
        for (peer, id) in pending {
            self.cancel(&peer, &id);
        }
        self.peers.clear();
        self.blob_failures.clear();
        self.hint_started.clear();
        for dir in ["peers", "blob-incoming", "hints"] {
            remove_dir(&self.dirs.root.join(dir));
        }
        self.outbox.hints.peers.clear();
        self.outbox.save(&self.dirs)
    }
}

/// The same for a group folder without an open store (the daemon is not reachable).
fn forget_offline(data_dir: &Path, self_id: &str, limits: &crate::group::Limits) {
    let dirs = GroupDirs::new(&data_dir.join(self_id));
    for dir in ["peers", "blob-incoming", "hints"] {
        remove_dir(&dirs.root.join(dir));
    }
    if dirs.outbox().exists() {
        if let Ok(mut outbox) = Outbox::open(&dirs, self_id, None, limits) {
            outbox.hints.peers.clear();
            let _ = outbox.save(&dirs);
        }
    }
}

impl GroupRemote {
    /// Local part of `forget` with or without a connection.
    pub(crate) fn forget_local(&mut self) {
        if let Some(mut store) = self.link.store.take() {
            if let Err(e) = store.forget_local() {
                self.notices
                    .log(format!("forgetting local state failed: {e}"));
            }
            self.link.last_pass = None;
            return;
        }
        let Ok(entries) = fs::read_dir(&self.data_dir) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if valid_device_id(&name) && entry.path().join("group").is_dir() {
                forget_offline(&self.data_dir, &name, &self.limits);
            }
        }
    }
}
