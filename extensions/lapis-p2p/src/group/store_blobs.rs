//! The blob calls of `GroupStore`: `has_blobs`, `put_blob` and `get_blob`.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use super::fsx::copy_to_tmp;
use super::ids::check_hash;
use super::layout::rel_blob;
use super::outbox_blobs::PutOutcome;
use super::peer_state::PullKind;
use super::store::GroupStore;
use super::{GroupError, Result};

impl GroupStore {
    /// The hashes this device or any member is known to hold, in input order, deduplicated.
    pub fn has_blobs(&self, hashes: &[String]) -> Result<Vec<String>> {
        if hashes.len() > self.cfg.limits.max_has_blobs {
            return Err(GroupError::bad_request("too many hashes"));
        }
        hashes.iter().try_for_each(|h| check_hash(h))?;
        let mut known: BTreeSet<String> = BTreeSet::new();
        for id in self.members.ids() {
            known.extend(self.peer_blobs(&id));
        }
        let mut seen = BTreeSet::new();
        Ok(hashes
            .iter()
            .filter(|h| known.contains(*h) || self.outbox.has_blob(&self.dirs, h))
            .filter(|h| seen.insert((*h).clone()))
            .cloned()
            .collect())
    }

    /// Whether every member is online and its published blob index is fully fetched (its
    /// newest known head's `blobIndex` deltas are all here), so a blob no member lists is
    /// really absent from the group right now.
    pub fn blob_index_complete(&self) -> Result<bool> {
        let online = self.online()?;
        Ok(self.members.ids().iter().all(|id| {
            online.get(id) == Some(&true)
                && self.peers.get(id).is_some_and(|rt| {
                    rt.state.known_head > 0
                        && rt.state.blob_index_fetched >= rt.state.head_blob_index
                })
        }))
    }

    /// Adds a local file as blob `hash` (queued for the next published blob index).
    pub fn put_blob(&mut self, hash: &str, path: &Path) -> Result<PutOutcome> {
        self.guard_publish()?;
        let cap = self.cfg.limits.max_blob_bytes;
        self.outbox.put_blob(&self.dirs, hash, path, cap)
    }

    /// Copies blob `hash` to the absolute `dest`. Starts a pull and answers `group.pending`
    /// when only a connected member has it.
    pub fn get_blob(&mut self, hash: &str, dest: &Path) -> Result<u64> {
        check_hash(hash)?;
        let parent = match dest.parent() {
            Some(parent) if dest.is_absolute() => parent,
            _ => {
                return Err(GroupError::bad_request(
                    "dest must be an absolute file path",
                ))
            }
        };
        if self.outbox.has_blob(&self.dirs, hash) {
            fs::create_dir_all(parent)?;
            let src = self.dirs.share_file(&rel_blob(hash));
            let (tmp, got, size) = copy_to_tmp(parent, &src, self.cfg.limits.max_blob_bytes)?;
            if got != hash {
                super::fsx::remove_quiet(&tmp);
                return Err(GroupError::integrity(format!(
                    "local blob {hash} is damaged"
                )));
            }
            fs::rename(&tmp, dest)?;
            return Ok(size);
        }
        if let Some(message) = self.blob_failures.remove(hash) {
            return Err(GroupError::integrity(message));
        }
        let kind = PullKind::Blob {
            hash: hash.to_owned(),
        };
        if self.peers.values().any(|rt| rt.state.is_pending(&kind)) {
            return Err(GroupError::pending(format!("blob {hash} is being pulled")));
        }
        let holders: Vec<String> = self
            .members
            .ids()
            .into_iter()
            .filter(|id| self.peer_blobs(id).iter().any(|h| h == hash))
            .collect();
        if holders.is_empty() {
            return Err(GroupError::not_found(format!("no member has blob {hash}")));
        }
        let online = self.online()?;
        let Some(peer) = holders.into_iter().find(|id| online.get(id) == Some(&true)) else {
            return Err(GroupError::peer_offline(format!(
                "every member with blob {hash} is offline"
            )));
        };
        self.guard_share()?;
        self.ensure_peers()?;
        self.issue(&peer, kind)?;
        self.save_peers()?;
        Err(GroupError::pending(format!(
            "blob {hash} is being pulled from {peer}"
        )))
    }
}
