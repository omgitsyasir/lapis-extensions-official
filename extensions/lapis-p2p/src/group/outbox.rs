//! This device's side of the share: op batches, index pages, blob-index deltas, blobs and one
//! head per push, all written as new files; plus `outbox.json` (pending blobs and hints).
//!
//! Push order: op, index page (when full), blob-index deltas, head, `outbox.json`, prune.
//! `open` recovers from a crash between any two steps by writing only missing files.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};

use super::fsx::{
    blake3_file, blake3_hex, names, place_new, read_capped, remove_quiet, replace_atomic,
};
use super::hints::HintBook;
use super::ids::{parse_op_name, parse_seq_file};
use super::layout::*;
use super::{GroupError, Limits, Result, INDEX_PAGE};

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct OutboxFile {
    v: u32,
    #[serde(default)]
    pending_blobs: Vec<String>,
    #[serde(default)]
    hints: HintBook,
}

/// The local outbox.
#[derive(Debug)]
pub struct Outbox {
    self_id: String,
    /// Published in every head as `engineDeviceId`.
    engine_device_id: Option<String>,
    pub seq: u64,
    /// Entries of the seqs after the last full index page.
    pub tail: Vec<OpEntry>,
    pub pages: u64,
    /// Blob-index deltas published so far.
    pub blob_index: u64,
    /// Blobs placed but not yet in a published delta.
    pub pending_blobs: Vec<String>,
    pub hints: HintBook,
    /// Why the last prune after a push failed, if it did.
    pub prune_error: Option<String>,
    batches: HashMap<String, u64>,
}

fn max_seq_file(dir: &Path) -> Result<Option<u64>> {
    Ok(names(dir)?.iter().filter_map(|n| parse_seq_file(n)).max())
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

impl Outbox {
    /// Loads and repairs the outbox.
    pub fn open(
        dirs: &GroupDirs,
        self_id: &str,
        engine_device_id: Option<String>,
        limits: &Limits,
    ) -> Result<Outbox> {
        let share = dirs.share();
        for sub in ["heads", "index", "ops", "blobidx", "blobs"] {
            fs::create_dir_all(share.join(sub))?;
        }
        fs::create_dir_all(dirs.tmp())?;
        let file: OutboxFile = if dirs.outbox().exists() {
            let bytes = read_capped(&dirs.outbox(), 64 << 20)?;
            serde_json::from_slice(&bytes)
                .map_err(|e| GroupError::io(format!("outbox.json: {e}")))?
        } else {
            OutboxFile::default()
        };
        let mut by_seq = BTreeMap::new();
        let mut batches = HashMap::new();
        for name in names(&share.join("ops"))? {
            if let Some((seq, batch)) = parse_op_name(&name) {
                batches.insert(batch.clone(), seq);
                by_seq.insert(seq, batch);
            }
        }
        let mut ob = Outbox {
            self_id: self_id.to_owned(),
            engine_device_id,
            seq: by_seq.keys().next_back().copied().unwrap_or(0),
            tail: Vec::new(),
            pages: 0,
            blob_index: max_seq_file(&share.join("blobidx"))?.unwrap_or(0),
            pending_blobs: file.pending_blobs,
            hints: file.hints,
            prune_error: None,
            batches,
        };
        let base = match max_seq_file(&share.join("heads"))? {
            Some(h) => {
                let bytes = read_capped(&dirs.share_file(&rel_head(h)), limits.max_meta_bytes)?;
                let head = verify_head(&bytes, self_id, h, 0)?;
                ob.pages = head.pages;
                ob.tail = head.ops;
                h
            }
            None => {
                ob.pages = max_seq_file(&share.join("index"))?.map_or(0, |p| p + 1);
                ob.pages * INDEX_PAGE
            }
        };
        for seq in base + 1..=ob.seq {
            let batch = by_seq
                .get(&seq)
                .ok_or_else(|| GroupError::integrity(format!("op {seq} is missing")))?;
            let path = dirs.share_file(&rel_op(seq, batch));
            let (blake3, size) = blake3_file(&path, limits.max_batch_bytes)?;
            ob.append(
                dirs,
                OpEntry {
                    seq,
                    batch_id: batch.clone(),
                    size,
                    blake3,
                },
            )?;
        }
        if ob.seq > 0 && !dirs.share_file(&rel_head(ob.seq)).exists() {
            ob.write_head(dirs)?;
        }
        Ok(ob)
    }

    /// The seq of an already pushed batch.
    pub fn seq_of(&self, batch_id: &str) -> Option<u64> {
        self.batches.get(batch_id).copied()
    }

    pub fn save(&self, dirs: &GroupDirs) -> Result<()> {
        let file = OutboxFile {
            v: 1,
            pending_blobs: self.pending_blobs.clone(),
            hints: self.hints.clone(),
        };
        replace_atomic(&dirs.tmp(), &dirs.outbox(), &to_bytes(&file)?)
    }

    /// Adds an entry to the tail, writing the index page when it fills.
    fn append(&mut self, dirs: &GroupDirs, entry: OpEntry) -> Result<()> {
        let seq = entry.seq;
        self.tail.push(entry);
        if seq.is_multiple_of(INDEX_PAGE) {
            let page = IndexPage {
                v: 1,
                device_id: self.self_id.clone(),
                page: seq / INDEX_PAGE - 1,
                ops: std::mem::take(&mut self.tail),
            };
            place_new(
                &dirs.tmp(),
                &dirs.share_file(&rel_index(page.page)),
                &to_bytes(&page)?,
            )?;
            self.pages = seq / INDEX_PAGE;
        }
        Ok(())
    }

    fn write_head(&self, dirs: &GroupDirs) -> Result<()> {
        let head = Head {
            v: 1,
            device_id: self.self_id.clone(),
            seq: self.seq,
            created_at_ms: now_ms(),
            pages: self.pages,
            ops: self.tail.clone(),
            blob_index: self.blob_index,
            engine_device_id: self.engine_device_id.clone(),
        };
        place_new(
            &dirs.tmp(),
            &dirs.share_file(&rel_head(self.seq)),
            &to_bytes(&head)?,
        )?;
        Ok(())
    }

    fn publish_blobs(&mut self, dirs: &GroupDirs) -> Result<()> {
        let pending = std::mem::take(&mut self.pending_blobs);
        for chunk in pending.chunks(DELTA_HASHES) {
            let delta = BlobIndexDelta {
                v: 1,
                device_id: self.self_id.clone(),
                n: self.blob_index + 1,
                hashes: chunk.to_vec(),
            };
            place_new(
                &dirs.tmp(),
                &dirs.share_file(&rel_blobidx(delta.n)),
                &to_bytes(&delta)?,
            )?;
            self.blob_index = delta.n;
        }
        Ok(())
    }

    fn push_steps(&mut self, dirs: &GroupDirs, batch_id: &str, bytes: &[u8]) -> Result<u64> {
        let seq = self.seq + 1;
        place_new(&dirs.tmp(), &dirs.share_file(&rel_op(seq, batch_id)), bytes)?;
        self.seq = seq;
        self.batches.insert(batch_id.to_owned(), seq);
        let entry = OpEntry {
            seq,
            batch_id: batch_id.to_owned(),
            size: bytes.len() as u64,
            blake3: blake3_hex(bytes),
        };
        self.append(dirs, entry)?;
        self.publish_blobs(dirs)?;
        self.write_head(dirs)?;
        self.save(dirs)?;
        Ok(seq)
    }

    /// Pushes one batch (the caller checked its size); a known batch id returns its seq.
    pub fn push(
        &mut self,
        dirs: &GroupDirs,
        batch_id: &str,
        bytes: &[u8],
        limits: &Limits,
    ) -> Result<u64> {
        if let Some(seq) = self.seq_of(batch_id) {
            return Ok(seq);
        }
        let written = self.push_steps(dirs, batch_id, bytes);
        let seq = match written {
            Ok(seq) => seq,
            Err(e) => {
                // Reload from disk so memory matches what was written.
                let engine = self.engine_device_id.clone();
                if let Ok(fresh) = Outbox::open(dirs, &self.self_id, engine, limits) {
                    *self = fresh;
                }
                return Err(e);
            }
        };
        // The batch is published; a failed prune is only reported.
        self.prune_error = prune_heads(dirs, limits.keep_heads, limits.head_grace)
            .err()
            .map(|e| e.to_string());
        Ok(seq)
    }
}

/// Deletes all but the newest `keep` heads; a head goes only when the next newer one is at
/// least `grace` old, so a peer that just learned of it can still pull it.
pub fn prune_heads(dirs: &GroupDirs, keep: usize, grace: Duration) -> Result<usize> {
    let dir = dirs.share().join("heads");
    let mut heads: Vec<u64> = names(&dir)?
        .iter()
        .filter_map(|n| parse_seq_file(n))
        .collect();
    heads.sort_unstable();
    let keep = keep.max(1);
    let mut removed = 0;
    for i in 0..heads.len().saturating_sub(keep) {
        let newer = dirs.share_file(&rel_head(heads[i + 1]));
        let age = fs::metadata(&newer)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| SystemTime::now().duration_since(t).ok())
            .unwrap_or(Duration::ZERO);
        if age >= grace {
            remove_quiet(&dirs.share_file(&rel_head(heads[i])));
            removed += 1;
        }
    }
    Ok(removed)
}
