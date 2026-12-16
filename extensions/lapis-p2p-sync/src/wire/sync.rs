//! Params of `pushOps`, `pullOps`, `hasBlobs`, `putBlob` and `getBlob`, and the `pullOps`
//! result built from stored batch texts without re-encoding an op.

use std::path::PathBuf;

use serde::de::IgnoredAny;
use serde::Deserialize;
use serde_json::value::RawValue;

use super::setup::params;
use crate::backend::Request;
use crate::error::RpcError;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Push {
    remote_id: String,
    batch_id: String,
    ops: Box<RawValue>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Pull {
    remote_id: String,
    #[serde(default)]
    cursor: Option<String>,
    limit: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Has {
    remote_id: String,
    hashes: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Put {
    remote_id: String,
    hash: String,
    size_bytes: u64,
    path: PathBuf,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Get {
    remote_id: String,
    hash: String,
    path: PathBuf,
}

/// `None` when `method` is not one of these.
pub(crate) fn decode(method: &str, p: &str) -> Option<Result<Request, RpcError>> {
    Some(match method {
        "pushOps" => params::<Push>(p).and_then(|push| {
            let ops = push.ops.get();
            let count = serde_json::from_str::<Vec<IgnoredAny>>(ops)
                .map_err(|_| RpcError::invalid_params("invalid params: ops must be an array"))?
                .len();
            Ok(Request::PushOps {
                remote_id: push.remote_id,
                batch_id: push.batch_id,
                ops: ops.to_owned(),
                count,
            })
        }),
        "pullOps" => params::<Pull>(p).map(|pull| Request::PullOps {
            remote_id: pull.remote_id,
            cursor: pull.cursor,
            limit: usize::try_from(pull.limit.max(1)).unwrap_or(usize::MAX),
        }),
        "hasBlobs" => params::<Has>(p).map(|h| Request::HasBlobs {
            remote_id: h.remote_id,
            hashes: h.hashes,
        }),
        "putBlob" => params::<Put>(p).map(|b| Request::PutBlob {
            remote_id: b.remote_id,
            hash: b.hash,
            size_bytes: b.size_bytes,
            path: b.path,
        }),
        "getBlob" => params::<Get>(p).map(|b| Request::GetBlob {
            remote_id: b.remote_id,
            hash: b.hash,
            path: b.path,
        }),
        _ => return None,
    })
}

/// `{"ops":[...],"cursor":"...","more":bool}` with the ops of every batch (each a JSON array
/// text) in order, their text unchanged.
pub fn page_json(batches: &[String], cursor: &str, more: bool) -> String {
    let mut ops = String::new();
    for batch in batches {
        let inner = batch
            .trim()
            .strip_prefix('[')
            .and_then(|b| b.strip_suffix(']'))
            .unwrap_or("")
            .trim();
        if inner.is_empty() {
            continue;
        }
        if !ops.is_empty() {
            ops.push(',');
        }
        ops.push_str(inner);
    }
    let cursor = serde_json::Value::String(cursor.to_owned());
    format!("{{\"ops\":[{ops}],\"cursor\":{cursor},\"more\":{more}}}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_join_batches_unchanged() {
        let batches = [
            "[{\"a\": 1}, 2]".to_owned(),
            " [] ".to_owned(),
            "[3]".to_owned(),
        ];
        let text = page_json(&batches, "c\"1", true);
        assert_eq!(
            text,
            r#"{"ops":[{"a": 1}, 2,3],"cursor":"c\"1","more":true}"#
        );
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["ops"].as_array().unwrap().len(), 3);
        assert_eq!(
            page_json(&[], "", false),
            r#"{"ops":[],"cursor":"","more":false}"#
        );
    }
}
