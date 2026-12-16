//! hasBlobs / putBlob / getBlob on the wire: limits, idempotency, integrity, cancellation,
//! concurrency and progress.

mod support;

use std::path::{Path, PathBuf};
use std::time::Duration;

use lapis_remote_store::crypto::blake3_hex;
use serde_json::{json, Value};
use support::wire::{Wire, RID};

fn write(w: &Wire, name: &str, content: &[u8]) -> (String, String) {
    let path = w.dir.path().join(name);
    std::fs::write(&path, content).unwrap();
    (blake3_hex(content), path.to_string_lossy().into_owned())
}

fn put_params(hash: &str, size: usize, path: &str) -> Value {
    json!({"remoteId": RID, "hash": hash, "sizeBytes": size, "path": path})
}

fn find(dir: &Path, name: &str) -> Option<PathBuf> {
    for entry in std::fs::read_dir(dir).ok()? {
        let path = entry.unwrap().path();
        if path.is_dir() {
            if let Some(found) = find(&path, name) {
                return Some(found);
            }
        } else if path.file_name().and_then(|n| n.to_str()) == Some(name) {
            return Some(path);
        }
    }
    None
}

#[tokio::test]
async fn has_blobs_limit_duplicates_and_order() {
    let mut w = Wire::start();
    w.ready_fs("none").await;
    let mut present = Vec::new();
    for i in 0..3 {
        let content = format!("blob {i}");
        let (hash, path) = write(&w, &format!("{i}.bin"), content.as_bytes());
        w.ok("putBlob", put_params(&hash, content.len(), &path))
            .await;
        present.push(hash);
    }
    let absent = blake3_hex(b"absent");
    let asked = json!([present[2], absent, present[0], present[2], present[1]]);
    let r = w
        .ok("hasBlobs", json!({"remoteId": RID, "hashes": asked}))
        .await;
    assert_eq!(r["present"], json!([present[2], present[0], present[1]]));
    let many: Vec<String> = (0..1001)
        .map(|i| blake3_hex(format!("{i}").as_bytes()))
        .collect();
    let code = w
        .err_code("hasBlobs", json!({"remoteId": RID, "hashes": many}))
        .await;
    assert_eq!(code, "remote.bad-request");
}

#[tokio::test]
async fn put_blob_rules() {
    let mut w = Wire::start();
    w.ready_fs("none").await;
    let (hash, path) = write(&w, "a.bin", b"some content");
    w.ok("putBlob", put_params(&hash, 12, &path)).await;
    assert_eq!(
        w.ok("putBlob", put_params(&hash, 12, &path)).await,
        json!({})
    );
    let code = w.err_code("putBlob", put_params(&hash, 13, &path)).await;
    assert_eq!(code, "remote.bad-request");
    let other = blake3_hex(b"other content");
    assert_eq!(
        w.err_code("putBlob", put_params(&other, 12, &path)).await,
        "remote.integrity"
    );
    let rel = w.err_code("putBlob", put_params(&hash, 12, "a.bin")).await;
    assert_eq!(rel, "remote.bad-request");
    assert_eq!(std::fs::read(&path).unwrap(), b"some content");
}

#[tokio::test]
async fn tampered_blob_is_integrity_and_leaves_no_file() {
    let mut w = Wire::start();
    let root = w.ready_fs("none").await;
    let (hash, path) = write(&w, "a.bin", b"original");
    w.ok("putBlob", put_params(&hash, 8, &path)).await;
    let stored = find(Path::new(&root), &hash).expect("stored object");
    std::fs::write(stored, b"tampered").unwrap();
    let dest = w.dir.path().join("out.bin");
    let params = json!({"remoteId": RID, "hash": hash, "path": dest.to_string_lossy()});
    assert_eq!(w.err_code("getBlob", params).await, "remote.integrity");
    assert!(!dest.exists());
}

#[tokio::test]
async fn cancelled_get_blob_never_writes_and_is_not_answered() {
    let mut w = Wire::start();
    w.ready_fs("none").await;
    let content = vec![3u8; 8 * 1024 * 1024];
    let (hash, path) = write(&w, "big.bin", &content);
    w.ok("putBlob", put_params(&hash, content.len(), &path))
        .await;
    let dest = w.dir.path().join("down.bin");
    let get = json!({"jsonrpc": "2.0", "id": 50, "method": "getBlob",
        "params": {"remoteId": RID, "hash": hash, "path": dest.to_string_lossy()}});
    w.send(&get).await;
    w.notify("$/cancel", json!({"id": 50})).await;
    assert_eq!(
        w.ok("status", json!({"remoteId": RID})).await["state"],
        "ok"
    );
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(
        w.ok("status", json!({"remoteId": RID})).await["state"],
        "ok"
    );
    assert!(!dest.exists());
    let leftovers = std::fs::read_dir(w.dir.path())
        .unwrap()
        .filter(|e| {
            e.as_ref()
                .unwrap()
                .file_name()
                .to_string_lossy()
                .ends_with(".lrs-tmp")
        })
        .count();
    assert_eq!(leftovers, 0);
    w.shutdown().await;
    assert!(
        w.buffered.iter().all(|m| m.get("id") != Some(&json!(50))),
        "{:?}",
        w.buffered
    );
}

#[tokio::test]
async fn eight_concurrent_requests_are_all_answered() {
    let mut w = Wire::start();
    w.ready_fs("none").await;
    let (hash, path) = write(&w, "c.bin", b"concurrent");
    for id in 1..=8u64 {
        let (method, params) = match id % 4 {
            0 => ("status", json!({"remoteId": RID})),
            1 => ("hasBlobs", json!({"remoteId": RID, "hashes": [hash]})),
            2 => (
                "pullOps",
                json!({"remoteId": RID, "cursor": null, "limit": 10}),
            ),
            _ => ("putBlob", put_params(&hash, 10, &path)),
        };
        w.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))
            .await;
    }
    for id in 1..=8u64 {
        let r = w.response(&json!(id)).await;
        assert!(r.get("result").is_some(), "{r}");
    }
}

#[tokio::test]
async fn progress_names_the_request_and_stays_small() {
    let mut w = Wire::start();
    w.ready_fs("none").await;
    let content = vec![9u8; 4096];
    let (hash, path) = write(&w, "p.bin", &content);
    w.send(&json!({"jsonrpc": "2.0", "id": 77, "method": "putBlob",
        "params": put_params(&hash, 4096, &path)}))
        .await;
    w.response(&json!(77)).await;
    let down = w.dir.path().join("got.bin");
    w.send(&json!({"jsonrpc": "2.0", "id": 78, "method": "getBlob",
        "params": {"remoteId": RID, "hash": hash, "path": down.to_string_lossy()}}))
        .await;
    assert_eq!(
        w.response(&json!(78)).await["result"],
        json!({"sizeBytes": 4096})
    );
    let progress: Vec<&Value> = w
        .buffered
        .iter()
        .filter(|m| m["method"] == "progress")
        .collect();
    let count = |id: u64| {
        progress
            .iter()
            .filter(|m| m["params"]["requestId"] == id)
            .count()
    };
    assert!(
        (1..=2).contains(&count(77)) && (1..=2).contains(&count(78)),
        "{progress:?}"
    );
    assert_eq!(progress.len(), count(77) + count(78));
    for p in &progress {
        assert_eq!(p["params"]["bytesTotal"], 4096);
    }
}
