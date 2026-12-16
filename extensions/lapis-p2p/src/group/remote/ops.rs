//! `pushOps` and `pullOps` of the bound instance. A batch is the JSON array text the wire
//! built from the ops as received; pages are cut at batch boundaries.

use serde::de::IgnoredAny;

use super::{GroupRemote, RemoteFailure};
use crate::group::cursor::Cursor;
use crate::group::ids::valid_engine_device_id;
use crate::group::GroupError;

/// A stored batch larger than this is skipped on pull (it could not be sent in one line).
pub const MAX_STORED_BATCH: usize = 7 * 1024 * 1024;

/// One page of `pullOps`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    /// The taken batches, each a JSON array of ops as stored, in order.
    pub batches: Vec<String>,
    /// Ops in `batches`.
    pub ops: usize,
    /// The input cursor advanced over the taken (and skipped) batches only.
    pub cursor: String,
    pub more: bool,
    /// Batches skipped because they are not a sendable JSON array: (device id, seq).
    pub skipped: Vec<(String, u64)>,
}

/// The op count of a batch, when it is a JSON array no larger than [`MAX_STORED_BATCH`].
fn op_count(bytes: &[u8]) -> Option<usize> {
    if bytes.len() > MAX_STORED_BATCH {
        return None;
    }
    serde_json::from_slice::<Vec<IgnoredAny>>(bytes)
        .ok()
        .map(|v| v.len())
}

impl GroupRemote {
    /// Publishes one batch of `count` ops (`batch` is their JSON array text). Idempotent by
    /// `batch_id` (a lowercase UUID); an empty batch is accepted and writes nothing.
    pub fn push(
        &mut self,
        remote_id: &str,
        batch_id: &str,
        batch: &str,
        count: usize,
    ) -> Result<usize, RemoteFailure> {
        self.check(remote_id)?;
        if !valid_engine_device_id(batch_id) {
            return Err(GroupError::bad_request("batchId must be a lowercase UUID").into());
        }
        if count == 0 {
            return Ok(0);
        }
        let max = self.limits.max_batch_bytes;
        if batch.len() as u64 > max {
            return Err(GroupError::bad_request(format!(
                "the batch is {} bytes of op JSON, the limit is {max}",
                batch.len()
            ))
            .into());
        }
        let store = self.store(remote_id)?;
        store.push_ops(batch_id, batch.as_bytes())?;
        self.notices.status_dirty = true;
        Ok(count)
    }

    /// Runs one pass, then returns members' batches after `cursor`: a batch is taken when
    /// the page is empty or it keeps the page within `limit` ops and `max_bytes`; the first
    /// batch that does not fit ends the page (`more`) and is not consumed.
    pub fn pull_page(
        &mut self,
        remote_id: &str,
        cursor: Option<&str>,
        limit: usize,
        max_bytes: usize,
    ) -> Result<Page, RemoteFailure> {
        self.check(remote_id)?;
        let mut next = match cursor {
            Some("") => return Err(RemoteFailure::CursorExpired),
            other => Cursor::decode(other).map_err(|_| RemoteFailure::CursorExpired)?,
        };
        let pulled = self.store(remote_id)?.pull_ops(cursor)?;
        let mut page = Page {
            batches: Vec::new(),
            ops: 0,
            cursor: String::new(),
            more: pulled.more,
            skipped: Vec::new(),
        };
        let mut bytes = 0usize;
        for batch in pulled.batches {
            let Some(n) = op_count(&batch.bytes) else {
                page.skipped.push((batch.device_id.clone(), batch.seq));
                next.advance(&batch.device_id, batch.seq);
                continue;
            };
            let len = batch.bytes.len();
            let fits = page.ops + n <= limit.max(1) && bytes + len <= max_bytes;
            if !page.batches.is_empty() && !fits {
                page.more = true;
                break;
            }
            next.advance(&batch.device_id, batch.seq);
            page.ops += n;
            bytes += len;
            page.batches
                .push(String::from_utf8_lossy(&batch.bytes).into_owned());
        }
        for (device, seq) in &page.skipped {
            self.notices.log(format!(
                "skipped op batch {seq} of device {device}: not a sendable JSON array"
            ));
        }
        page.cursor = next.encode();
        Ok(page)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn op_counts() {
        assert_eq!(op_count(b"[]"), Some(0));
        assert_eq!(op_count(br#"[{"a":1}, 2 ,"x"]"#), Some(3));
        assert_eq!(op_count(b"{}"), None);
        assert_eq!(op_count(b"not json"), None);
    }
}
