//! `hasBlobs`, `putBlob` and `getBlob`. Hashes are plaintext BLAKE3 hex; blobs are read and
//! written whole (at most 256 MiB).

use std::path::PathBuf;
use std::sync::Arc;

use serde::Deserialize;
use serde_json::json;

use super::error::{from_store, Ctx, RpcError};
use super::instance::WIRE_LIMITS;
use super::{params, send_progress, Handled, Req, Shared};
use crate::oauth::token::HttpPost;
use crate::StoreError;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HasParams {
    remote_id: String,
    hashes: Vec<String>,
}

/// The asked hashes already stored, in input order without duplicates.
pub(crate) async fn has_blobs<H: HttpPost>(sh: &Arc<Shared<H>>, p: &str) -> Handled {
    let p: HasParams = params(p)?;
    let inst = sh.reg.get(&p.remote_id)?;
    if p.hashes.len() > WIRE_LIMITS.max_has_blobs {
        return Err(RpcError::bad_request(format!(
            "at most {} hashes per call",
            WIRE_LIMITS.max_has_blobs
        )));
    }
    let store = inst.store()?;
    let present = store
        .has_blobs(&p.hashes)
        .await
        .map_err(|e| from_store(&e, Ctx::General))?;
    Ok(json!({ "present": present }).into())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PutParams {
    remote_id: String,
    hash: String,
    size_bytes: u64,
    path: String,
}

/// Uploads the file at `path` (only read, never changed); a stored blob is success.
pub(crate) async fn put_blob<H: HttpPost>(sh: &Arc<Shared<H>>, req: &Req, p: &str) -> Handled {
    let p: PutParams = params(p)?;
    let inst = sh.reg.get(&p.remote_id)?;
    let path = PathBuf::from(&p.path);
    if !path.is_absolute() {
        return Err(RpcError::bad_request("path must be absolute"));
    }
    let map = |e: StoreError| from_store(&e, Ctx::General);
    let size = tokio::fs::metadata(&path)
        .await
        .map_err(|e| map(StoreError::io(format!("{}: {e}", path.display()))))?
        .len();
    if size != p.size_bytes {
        return Err(RpcError::bad_request(format!(
            "the file is {size} bytes, sizeBytes says {}",
            p.size_bytes
        )));
    }
    if size > WIRE_LIMITS.max_blob_bytes {
        return Err(map(StoreError::too_large(format!(
            "the blob is {size} bytes, the limit is {}",
            WIRE_LIMITS.max_blob_bytes
        ))));
    }
    let store = inst.store()?;
    send_progress(&sh.out, &req.id, 0, size);
    store.put_blob(&p.hash, &path).await.map_err(map)?;
    send_progress(&sh.out, &req.id, size, size);
    Ok(json!({}).into())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GetParams {
    remote_id: String,
    hash: String,
    path: String,
}

/// Writes the plaintext to `path` through a temp file next to it; once cancelled, `path` is
/// never touched.
pub(crate) async fn get_blob<H: HttpPost>(sh: &Arc<Shared<H>>, req: &Req, p: &str) -> Handled {
    let p: GetParams = params(p)?;
    let inst = sh.reg.get(&p.remote_id)?;
    let store = inst.store()?;
    let size = store
        .get_blob_cancellable(&p.hash, &PathBuf::from(&p.path), req.cancel.clone())
        .await
        .map_err(|e| from_store(&e, Ctx::GetBlob))?;
    send_progress(&sh.out, &req.id, size, size);
    Ok(json!({ "sizeBytes": size }).into())
}
