//! Blobs in this device's share: placing, admitting and queueing them for the next
//! blob-index delta.

use std::path::Path;

use super::fsx::{copy_to_tmp, link_new, remove_quiet};
use super::ids::check_hash;
use super::layout::{rel_blob, GroupDirs};
use super::outbox::Outbox;
use super::{GroupError, Result};

/// What `put_blob` did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PutOutcome {
    Uploaded,
    AlreadyPresent,
}

impl Outbox {
    /// Whether this device holds the blob.
    pub fn has_blob(&self, dirs: &GroupDirs, hash: &str) -> bool {
        dirs.share_file(&rel_blob(hash)).is_file()
    }

    /// Copies a local file into the share as blob `hash`, checking its hash and size.
    pub fn put_blob(
        &mut self,
        dirs: &GroupDirs,
        hash: &str,
        src: &Path,
        cap: u64,
    ) -> Result<PutOutcome> {
        check_hash(hash)?;
        if self.has_blob(dirs, hash) {
            return Ok(PutOutcome::AlreadyPresent);
        }
        let (tmp, got, _) = copy_to_tmp(&dirs.tmp(), src, cap)?;
        if got != hash {
            remove_quiet(&tmp);
            return Err(GroupError::integrity(format!(
                "the file hashes to {got}, not {hash}"
            )));
        }
        self.admit_blob(dirs, hash, &tmp)?;
        Ok(PutOutcome::Uploaded)
    }

    /// Moves a verified file into the share as blob `hash` and queues it for publishing.
    pub fn admit_blob(&mut self, dirs: &GroupDirs, hash: &str, file: &Path) -> Result<()> {
        link_new(file, &dirs.share_file(&rel_blob(hash)))?;
        if !self.pending_blobs.iter().any(|h| h == hash) {
            self.pending_blobs.push(hash.to_owned());
        }
        self.save(dirs)
    }
}
