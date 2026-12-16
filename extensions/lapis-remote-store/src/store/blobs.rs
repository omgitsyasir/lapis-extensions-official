//! Content-addressed blobs: `lapis/v1/blobs/<xx>/<name>`, where `name` is the BLAKE3 hex
//! in plaintext mode and its HMAC under the name key when encrypted.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use opendal::ErrorKind;
use tokio::task::JoinSet;

use super::{PutOutcome, Session, Store};
use crate::crypto::{blake3_hex, blob_name, OVERHEAD};
use crate::layout::is_hash;
use crate::localfs::{check_dest, read_capped, write_atomic};
use crate::{Result, StoreError};

/// How many `exists` checks `has_blobs` runs at once.
const HAS_BLOBS_CONCURRENCY: usize = 16;

fn check_hash(hash: &str) -> Result<()> {
    if is_hash(hash) {
        Ok(())
    } else {
        Err(StoreError::bad_request(
            "hash must be 64 lowercase hex characters (BLAKE3)",
        ))
    }
}

fn key_of(s: &Session, hash: &str) -> String {
    match &s.keys {
        Some(k) => s.layout.blob_key(&blob_name(k, hash)),
        None => s.layout.blob_key(hash),
    }
}

impl Store {
    /// The subset of `hashes` already on the remote (input order, no duplicates).
    pub async fn has_blobs(&self, hashes: &[String]) -> Result<Vec<String>> {
        if hashes.len() > self.limits.max_has_blobs {
            return Err(StoreError::bad_request(format!(
                "at most {} hashes per call",
                self.limits.max_has_blobs
            )));
        }
        hashes.iter().try_for_each(|h| check_hash(h))?;
        let s = self.session().await?;
        let mut unique: Vec<&String> = Vec::new();
        for hash in hashes {
            if !unique.contains(&hash) {
                unique.push(hash);
            }
        }
        let mut present = vec![false; unique.len()];
        let mut tasks = JoinSet::new();
        let mut next = 0;
        while next < unique.len() || !tasks.is_empty() {
            while next < unique.len() && tasks.len() < HAS_BLOBS_CONCURRENCY {
                let (op, key, index) = (self.op.clone(), key_of(&s, unique[next]), next);
                tasks.spawn(async move { (index, op.exists(&key).await) });
                next += 1;
            }
            if let Some(joined) = tasks.join_next().await {
                let (index, exists) =
                    joined.map_err(|_| StoreError::io("blob check task failed"))?;
                present[index] = exists?;
            }
        }
        Ok(unique
            .into_iter()
            .zip(present)
            .filter(|(_, p)| *p)
            .map(|(h, _)| h.clone())
            .collect())
    }

    /// Uploads the file at `path`, whose BLAKE3 must be `hash`.
    pub async fn put_blob(&self, hash: &str, path: &Path) -> Result<PutOutcome> {
        check_hash(hash)?;
        let s = self.session().await?;
        let content = read_capped(path.to_path_buf(), self.limits.max_blob_bytes).await?;
        if blake3_hex(&content) != hash {
            return Err(StoreError::integrity("file content does not match hash"));
        }
        let key = key_of(&s, hash);
        if self.op.exists(&key).await? {
            return Ok(PutOutcome::AlreadyPresent);
        }
        let sealed = s.seal_obj(&key, &content)?;
        self.op.write(&key, sealed).await?;
        Ok(PutOutcome::Uploaded)
    }

    /// Downloads, verifies and atomically writes the blob to `dest` (absolute path);
    /// returns its size.
    pub async fn get_blob(&self, hash: &str, dest: &Path) -> Result<u64> {
        self.get_blob_inner(hash, dest, None).await
    }

    /// [`Store::get_blob`] that never touches `dest` once `cancel` is set: the flag is
    /// checked after the download and right before the final rename (a cancelled call
    /// removes its temp file and returns `store.io`).
    pub async fn get_blob_cancellable(
        &self,
        hash: &str,
        dest: &Path,
        cancel: Arc<AtomicBool>,
    ) -> Result<u64> {
        self.get_blob_inner(hash, dest, Some(cancel)).await
    }

    async fn get_blob_inner(
        &self,
        hash: &str,
        dest: &Path,
        cancel: Option<Arc<AtomicBool>>,
    ) -> Result<u64> {
        check_hash(hash)?;
        check_dest(dest)?;
        let s = self.session().await?;
        let key = key_of(&s, hash);
        let meta = match self.op.stat(&key).await {
            Ok(meta) => meta,
            Err(e) if e.kind() == ErrorKind::NotFound => {
                return Err(StoreError::not_found(format!(
                    "blob {hash} is not on the remote"
                )))
            }
            Err(e) => return Err(e.into()),
        };
        let overhead = if s.keys.is_some() { OVERHEAD as u64 } else { 0 };
        let limit = self.limits.max_blob_bytes + overhead;
        if meta.content_length() > limit {
            return Err(StoreError::too_large(format!(
                "remote object is {} bytes, the limit is {limit}",
                meta.content_length()
            )));
        }
        let raw = self.op.read(&key).await?.to_vec();
        if raw.len() as u64 > limit {
            return Err(StoreError::too_large("remote object grew past the limit"));
        }
        let plain = s.open_obj(&key, raw)?;
        if blake3_hex(&plain) != hash {
            return Err(StoreError::integrity(format!(
                "blob {hash} does not match its hash"
            )));
        }
        if cancel.as_ref().is_some_and(|c| c.load(Ordering::SeqCst)) {
            return Err(StoreError::io("cancelled"));
        }
        write_atomic(dest.to_path_buf(), plain, cancel).await
    }
}
