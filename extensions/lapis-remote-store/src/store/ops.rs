//! Op batches: `lapis/v1/ops/<deviceId>/<seq:020>-<batchId>.json[.enc]`, plus the device
//! records under `lapis/v1/devices/` that make each device's ops discoverable.

use std::time::{SystemTime, UNIX_EPOCH};

use opendal::ErrorKind;
use serde::{Deserialize, Serialize};

use super::{Device, OpBatch, PullResult, Session, Store};
use crate::config::validate_id;
use crate::cursor::Cursor;
use crate::layout::{parse_device_file, parse_op_file};
use crate::{Result, StoreError};

const MAX_DEVICE_NAME: usize = 256;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DeviceRecord {
    device_id: String,
    name: String,
    last_push_at_ms: u64,
    head_seq: u64,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
}

/// The last path segment of every file entry (directories skipped).
fn file_names(entries: &[opendal::Entry]) -> Vec<&str> {
    entries
        .iter()
        .map(|e| e.path())
        .filter(|p| !p.ends_with('/'))
        .filter_map(|p| p.rsplit('/').next())
        .collect()
}

impl Store {
    /// Lists a directory; a missing directory is empty.
    async fn list_dir(
        &self,
        dir: &str,
        start_after: Option<String>,
    ) -> Result<Vec<opendal::Entry>> {
        let mut req = self.op.list_with(dir).recursive(false);
        if let Some(s) = start_after.as_deref() {
            req = req.start_after(s);
        }
        match req.await {
            Ok(entries) => Ok(entries),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(Vec::new()),
            Err(e) => Err(e.into()),
        }
    }

    /// `(seq, batchId)` of every op of `dev` after `last`, sorted by seq.
    async fn list_ops(&self, s: &Session, dev: &str, last: u64) -> Result<Vec<(u64, String)>> {
        let start_after = self
            .op
            .info()
            .full_capability()
            .list_with_start_after
            .then(|| s.layout.ops_start_after(dev, last))
            .filter(|_| last > 0);
        let entries = self.list_dir(&s.layout.ops_dir(dev), start_after).await?;
        let mut ops: Vec<(u64, String)> = file_names(&entries)
            .into_iter()
            .filter_map(|n| parse_op_file(n, s.layout.encrypted))
            .filter(|(seq, _)| *seq > last)
            .collect();
        ops.sort();
        Ok(ops)
    }

    async fn write_device(&self, s: &Session, device: &Device, head_seq: u64) -> Result<()> {
        let record = DeviceRecord {
            device_id: device.id.clone(),
            name: device.name.clone(),
            last_push_at_ms: now_ms(),
            head_seq,
        };
        let json = serde_json::to_vec(&record)
            .map_err(|e| StoreError::io(format!("device record: {e}")))?;
        let key = s.layout.device_key(&device.id);
        let bytes = s.seal_obj(&key, &json)?;
        self.op.write(&key, bytes).await?;
        Ok(())
    }

    /// Appends one batch for `device`; returns its seq. Pushing a `batch_id` again
    /// returns the seq it already has and writes nothing.
    pub async fn push_ops(&self, device: &Device, batch_id: &str, bytes: &[u8]) -> Result<u64> {
        validate_id("device", &device.id)?;
        validate_id("batch", batch_id)?;
        if device.name.len() > MAX_DEVICE_NAME {
            return Err(StoreError::bad_request(
                "device name is longer than 256 bytes",
            ));
        }
        if bytes.len() as u64 > self.limits.max_batch_bytes {
            return Err(StoreError::too_large(format!(
                "batch is {} bytes, the limit is {}",
                bytes.len(),
                self.limits.max_batch_bytes
            )));
        }
        let s = self.session().await?;
        let mut retried = false;
        loop {
            let ops = self.list_ops(&s, &device.id, 0).await?;
            if let Some((seq, _)) = ops.iter().find(|(_, b)| b == batch_id) {
                return Ok(*seq);
            }
            if retried {
                return Err(StoreError::backend("concurrent push from the same device"));
            }
            let seq = ops.last().map_or(1, |(seq, _)| seq + 1);
            let device_key = s.layout.device_key(&device.id);
            if seq == 1 || !self.op.exists(&device_key).await? {
                self.write_device(&s, device, seq - 1).await?;
            }
            let key = s.layout.op_key(&device.id, seq, batch_id);
            let sealed = s.seal_obj(&key, bytes)?;
            if self.write_if_absent(&key, sealed).await? {
                self.write_device(&s, device, seq).await?;
                return Ok(seq);
            }
            retried = true;
        }
    }

    /// Batches after `cursor`, ordered by device id then seq, at most
    /// `max_pull_batches` per call (`more` says whether to call again).
    pub async fn pull_ops(&self, cursor: Option<&str>) -> Result<PullResult> {
        self.pull_ops_page(cursor, |_| true).await
    }

    /// [`Store::pull_ops`] with a page budget: each read batch is passed to `accept` before
    /// it joins the page. `false` ends the page with `more = true` and leaves the cursor before
    /// that batch, so the next call reads it again. To skip a batch, accept it and drop its
    /// content: the cursor then moves past it.
    pub async fn pull_ops_page(
        &self,
        cursor: Option<&str>,
        mut accept: impl FnMut(&OpBatch) -> bool,
    ) -> Result<PullResult> {
        let mut cursor = Cursor::decode(cursor)?;
        let s = self.session().await?;
        let entries = self.list_dir(s.layout.devices_dir(), None).await?;
        let mut devices: Vec<String> = file_names(&entries)
            .into_iter()
            .filter_map(|n| parse_device_file(n, s.layout.encrypted))
            .collect();
        devices.sort();
        devices.dedup();
        let max = self.limits.max_pull_batches;
        let mut batches = Vec::new();
        let mut more = false;
        'devices: for dev in devices {
            let last = cursor.last(&dev);
            for (seq, batch_id) in self.list_ops(&s, &dev, last).await? {
                if batches.len() >= max {
                    more = true;
                    break 'devices;
                }
                let key = s.layout.op_key(&dev, seq, &batch_id);
                let raw = self.op.read(&key).await?.to_vec();
                let bytes = s.open_obj(&key, raw)?;
                let batch = OpBatch {
                    device_id: dev.clone(),
                    seq,
                    batch_id,
                    bytes,
                };
                if !accept(&batch) {
                    more = true;
                    break 'devices;
                }
                cursor.heads.insert(dev.clone(), seq);
                batches.push(batch);
            }
        }
        Ok(PullResult {
            batches,
            cursor: cursor.encode(),
            more,
        })
    }
}
