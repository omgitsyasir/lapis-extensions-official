//! `hasBlobs`, `putBlob` and `getBlob` of the bound instance. A `getBlob` that needs a pull
//! is parked and answered from `tick` once the blob arrives, no member can deliver it, or
//! the deadline passes; a cancelled one is dropped and its path is never touched.

use std::path::{Path, PathBuf};
use std::time::Duration;

use super::{GroupRemote, RemoteFailure};
use crate::group::{GroupError, GroupErrorCode, PutOutcome};

/// Most hashes per `hasBlobs`.
pub const MAX_HAS_BLOBS: usize = 1000;

/// What `get` did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GetOutcome {
    /// Written to the path; its size.
    Done(u64),
    /// Waiting for a member; the answer comes as a `RemoteEvent::BlobDone`.
    Parked,
    Failed(RemoteFailure),
}

/// A parked `getBlob`.
pub(crate) struct Parked {
    pub request: u64,
    pub hash: String,
    pub path: PathBuf,
    /// Clock time after which it is answered blob-unavailable.
    pub deadline: Duration,
}

impl GroupRemote {
    /// The asked hashes this device or a member holds, in input order without duplicates.
    pub fn has(
        &mut self,
        remote_id: &str,
        hashes: &[String],
    ) -> Result<Vec<String>, RemoteFailure> {
        self.check(remote_id)?;
        if hashes.len() > MAX_HAS_BLOBS {
            return Err(GroupError::bad_request(format!(
                "at most {MAX_HAS_BLOBS} hashes per call"
            ))
            .into());
        }
        Ok(self.store(remote_id)?.has_blobs(hashes)?)
    }

    /// Adds the file at the absolute `path` (only read) as blob `hash` of `size_bytes`.
    pub fn put(
        &mut self,
        remote_id: &str,
        hash: &str,
        size_bytes: u64,
        path: &Path,
    ) -> Result<PutOutcome, RemoteFailure> {
        self.check(remote_id)?;
        if !path.is_absolute() {
            return Err(GroupError::bad_request("path must be absolute").into());
        }
        let size = std::fs::metadata(path)
            .map_err(|e| GroupError::io(format!("{}: {e}", path.display())))?
            .len();
        if size != size_bytes {
            return Err(GroupError::bad_request(format!(
                "the file is {size} bytes, sizeBytes says {size_bytes}"
            ))
            .into());
        }
        let max = self.limits.max_blob_bytes;
        if size > max {
            return Err(GroupError::too_large(format!(
                "the blob is {size} bytes, the limit is {max}"
            ))
            .into());
        }
        let outcome = self.store(remote_id)?.put_blob(hash, path)?;
        Ok(outcome)
    }

    /// Writes blob `hash` to the absolute `path`, or parks the request (`request` names it
    /// in the later `BlobDone`).
    pub fn get(&mut self, request: u64, remote_id: &str, hash: &str, path: &Path) -> GetOutcome {
        if let Err(e) = self.check(remote_id) {
            return GetOutcome::Failed(e);
        }
        match self.try_get(remote_id, hash, path) {
            Ok(Some(size)) => GetOutcome::Done(size),
            Ok(None) => {
                self.parked.push(Parked {
                    request,
                    hash: hash.to_owned(),
                    path: path.to_owned(),
                    deadline: self.clock.now() + self.timing.get_blob_deadline,
                });
                GetOutcome::Parked
            }
            Err(e) => GetOutcome::Failed(e),
        }
    }

    /// Drops a parked request; `false` when it was not parked.
    pub fn cancel(&mut self, request: u64) -> bool {
        let before = self.parked.len();
        self.parked.retain(|p| p.request != request);
        self.parked.len() != before
    }

    /// Whether any `getBlob` is parked.
    pub fn has_parked(&self) -> bool {
        !self.parked.is_empty()
    }

    /// `Some(size)` when written, `None` while a member is still sending it.
    fn try_get(
        &mut self,
        remote_id: &str,
        hash: &str,
        path: &Path,
    ) -> Result<Option<u64>, RemoteFailure> {
        let store = self.store(remote_id)?;
        let err = match store.get_blob(hash, path) {
            Ok(size) => return Ok(Some(size)),
            Err(e) => e,
        };
        Err(match err.code {
            GroupErrorCode::Pending => return Ok(None),
            GroupErrorCode::PeerOffline | GroupErrorCode::Integrity => {
                RemoteFailure::BlobUnavailable(err.message)
            }
            GroupErrorCode::NotFound => match store.blob_index_complete() {
                Ok(true) => RemoteFailure::BlobNotFound(err.message),
                Ok(false) => RemoteFailure::BlobUnavailable(format!(
                    "{}; a member that may have it is offline or not fully read yet",
                    err.message
                )),
                Err(e) => RemoteFailure::Group(e),
            },
            _ => RemoteFailure::Group(err),
        })
    }

    /// Answers parked requests that are done, failed or past their deadline.
    pub(crate) fn settle_parked(&mut self) -> Vec<(u64, Result<u64, RemoteFailure>)> {
        let Some(remote_id) = self.bound.clone() else {
            return Vec::new();
        };
        let now = self.clock.now();
        let mut done = Vec::new();
        for p in std::mem::take(&mut self.parked) {
            let result = if self.link.store.is_none() {
                Some(Err(RemoteFailure::BlobUnavailable(
                    "the daemon is not reachable".to_owned(),
                )))
            } else {
                match self.try_get(&remote_id, &p.hash, &p.path) {
                    Ok(Some(size)) => Some(Ok(size)),
                    Ok(None) if now >= p.deadline => Some(Err(RemoteFailure::BlobUnavailable(
                        format!("blob {} did not arrive in time", p.hash),
                    ))),
                    Ok(None) => None,
                    Err(e) => Some(Err(e)),
                }
            };
            match result {
                Some(result) => done.push((p.request, result)),
                None => self.parked.push(p),
            }
        }
        done
    }
}
