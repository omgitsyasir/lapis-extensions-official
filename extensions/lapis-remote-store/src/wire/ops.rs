//! `pushOps` and `pullOps`. Each pushed batch is stored as the JSON text `[op1,op2,...]` made
//! of the ops exactly as received; a pull page returns that text unchanged.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::json;
use serde_json::value::RawValue;

use super::error::{from_store, Ctx, RpcError};
use super::{params, send_log, Handled, Reply, Shared};
use crate::cursor::Cursor;
use crate::oauth::token::HttpPost;
use crate::{Device, OpBatch, StoreError};

/// Largest pushed batch (and op JSON per pull page): pages stay under the 8 MiB line limit.
pub(crate) const MAX_PAGE_BYTES: usize = 6 * 1024 * 1024;
/// A stored batch larger than this is skipped on pull (it could not be sent).
pub(crate) const MAX_STORED_BATCH: usize = 7 * 1024 * 1024;
const DEFAULT_LIMIT: usize = 2000;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PushParams {
    remote_id: String,
    batch_id: String,
    ops: Vec<Box<RawValue>>,
}

/// Idempotent by `batchId` (the library finds an already stored batch and writes nothing).
pub(crate) async fn push_ops<H: HttpPost>(sh: &Arc<Shared<H>>, p: &str) -> Handled {
    let p: PushParams = params(p)?;
    let device_id = sh
        .reg
        .device_id()
        .ok_or_else(|| RpcError::bad_request("initialize first: no device id"))?;
    let inst = sh.reg.get(&p.remote_id)?;
    if p.ops.is_empty() {
        return Ok(json!({"accepted": 0}).into());
    }
    let mut text = String::from("[");
    for (i, op) in p.ops.iter().enumerate() {
        if i > 0 {
            text.push(',');
        }
        text.push_str(op.get());
    }
    text.push(']');
    if text.len() > MAX_PAGE_BYTES {
        return Err(RpcError::bad_request(format!(
            "the batch is {} bytes of op JSON, the limit is {MAX_PAGE_BYTES}",
            text.len()
        )));
    }
    let store = inst.store()?;
    let device = Device {
        id: device_id.clone(),
        name: device_id,
    };
    store
        .push_ops(&device, &p.batch_id, text.as_bytes())
        .await
        .map_err(|e| from_store(&e, Ctx::General))?;
    Ok(json!({"accepted": p.ops.len()}).into())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PullParams {
    remote_id: String,
    #[serde(default)]
    cursor: Option<String>,
    #[serde(default)]
    limit: Option<usize>,
}

#[derive(Serialize)]
struct Page<'a> {
    ops: &'a [Box<RawValue>],
    cursor: &'a str,
    more: bool,
}

/// What a pull page has taken so far.
struct Budget {
    limit: usize,
    ops: Vec<Box<RawValue>>,
    bytes: usize,
    skipped: Vec<(String, u64)>,
}

impl Budget {
    /// Whether `batch` joins the page. A stored batch that is not a JSON array (or too big to
    /// send) is accepted and dropped, so the cursor moves past it.
    fn accept(&mut self, batch: &OpBatch) -> bool {
        let parsed = (batch.bytes.len() <= MAX_STORED_BATCH)
            .then(|| serde_json::from_slice::<Vec<Box<RawValue>>>(&batch.bytes).ok())
            .flatten();
        let Some(list) = parsed else {
            self.skipped.push((batch.device_id.clone(), batch.seq));
            return true;
        };
        let len: usize = list.iter().map(|op| op.get().len() + 1).sum();
        let fits = self.ops.len() + list.len() <= self.limit && self.bytes + len <= MAX_PAGE_BYTES;
        if self.ops.is_empty() || fits {
            self.ops.extend(list);
            self.bytes += len;
            true
        } else {
            false
        }
    }
}

/// One page of ops after `cursor`; `""` or a cursor this store did not issue is
/// `remote.cursor-expired` (the engine pulls again from `null`).
pub(crate) async fn pull_ops<H: HttpPost>(sh: &Arc<Shared<H>>, p: &str) -> Handled {
    let p: PullParams = params(p)?;
    let inst = sh.reg.get(&p.remote_id)?;
    if let Some(c) = &p.cursor {
        if c.is_empty() || Cursor::decode(Some(c)).is_err() {
            return Err(RpcError::cursor_expired());
        }
    }
    let store = inst.store()?;
    let mut budget = Budget {
        limit: p.limit.unwrap_or(DEFAULT_LIMIT).max(1),
        ops: Vec::new(),
        bytes: 0,
        skipped: Vec::new(),
    };
    let page = store
        .pull_ops_page(p.cursor.as_deref(), |b| budget.accept(b))
        .await
        .map_err(|e| from_store(&e, Ctx::General))?;
    for (device, seq) in &budget.skipped {
        send_log(
            &sh.out,
            &format!("skipped stored op batch {seq} of device {device}: not a sendable JSON array"),
        );
    }
    let text = serde_json::to_string(&Page {
        ops: &budget.ops,
        cursor: &page.cursor,
        more: page.more,
    })
    .map_err(|e| from_store(&StoreError::io(format!("page: {e}")), Ctx::General))?;
    Ok(Reply::Raw(text))
}
