//! Core's Remote fixtures (v0.1.0-beta.11, vendored in fixtures/core/sidecar) for ops, blobs,
//! cancellation and notifications, replayed against the wire in process.

mod support;

use lapis_remote_store::crypto::blake3_hex;
use lapis_remote_store::wire::notify::{LogLine, RemoteChanged, StatusChanged};
use serde_json::{json, Value};
use support::fixture::{load, steps, Adapt, Replay};
use support::wire::{Wire, RID};

const AAAA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const BBBB: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

fn fixture_path(name: &str, step: usize) -> String {
    let f = load(name);
    steps(&f)[step]["send"]["params"]["path"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// Writes `content` to a temp file and uploads it with putBlob; returns (hash, path).
async fn put(w: &mut Wire, name: &str, content: &[u8]) -> (String, String) {
    let path = w.dir.path().join(name);
    std::fs::write(&path, content).unwrap();
    let hash = blake3_hex(content);
    let path = path.to_string_lossy().into_owned();
    let params = json!({"remoteId": RID, "hash": hash, "sizeBytes": content.len(), "path": path});
    assert_eq!(w.ok("putBlob", params).await, json!({}));
    (hash, path)
}

#[tokio::test]
async fn push_ops_ok() {
    let mut w = Wire::start();
    w.ready_fs("none").await;
    Replay::new("pushOps/ok", Adapt::default())
        .run(&mut w)
        .await;
}

#[tokio::test]
async fn pull_ops_pages() {
    let mut w = Wire::start();
    w.ready_fs("none").await;
    let fixture = steps(&load("pullOps/pages"));
    let want: Vec<Value> = [1, 3]
        .iter()
        .flat_map(|i| {
            fixture[*i]["expect"]["result"]["ops"]
                .as_array()
                .unwrap()
                .clone()
        })
        .collect();
    for (n, op) in want.iter().enumerate() {
        let params = json!({"remoteId": RID, "batchId": format!("7f9c0000-0000-4000-8000-00000000000{n}"), "ops": [op]});
        w.ok("pushOps", params).await;
    }
    // Page-agnostic: follow the cursor from the fixture's first request until more is false.
    let mut request = fixture[0]["send"].clone();
    let mut got = Vec::new();
    loop {
        w.send(&request).await;
        let r = w.response(&request["id"]).await["result"].clone();
        got.extend(r["ops"].as_array().unwrap().clone());
        let cursor = r["cursor"].as_str().unwrap();
        assert!(!cursor.is_empty() && cursor.bytes().all(|b| (0x20..0x7f).contains(&b)));
        if r["more"] == false {
            break;
        }
        request = fixture[2]["send"].clone();
        request["params"]["cursor"] = json!(cursor);
    }
    assert_eq!(got, want);
}

/// Settings maps (a game's extension settings with a null value and a tombstone, an
/// extension's config, a host's settings) pass through as received: pushed with the
/// fixture's ops, pulled back unchanged. Only the cursor is the store's own.
#[tokio::test]
async fn pull_ops_settings_ops_pass_through() {
    let mut w = Wire::start();
    w.ready_fs("none").await;
    let fixture = steps(&load("pullOps/settings-ops"));
    let want = fixture[1]["expect"]["result"]["ops"].clone();
    let kinds: Vec<&str> = want
        .as_array()
        .unwrap()
        .iter()
        .map(|op| op["kind"].as_str().unwrap())
        .collect();
    assert_eq!(
        kinds,
        [
            "gameExtensionSettings",
            "gameExtensionSettings",
            "gameExtensionSettings",
            "extensionConfig",
            "hostSettings"
        ]
    );
    let batch = "7f9c0000-0000-4000-8000-000000000101";
    let params = json!({"remoteId": RID, "batchId": batch, "ops": want});
    assert_eq!(w.ok("pushOps", params).await, json!({"accepted": 5}));
    let request = fixture[0]["send"].clone();
    w.send(&request).await;
    let got = w.response(&request["id"]).await;
    assert_eq!(got["id"], 7);
    assert_eq!(got["result"]["ops"], want);
    assert_eq!(got["result"]["more"], false);
    assert!(got["result"]["cursor"].is_string());
}

#[tokio::test]
async fn pull_ops_cursor_expired() {
    let mut w = Wire::start();
    w.ready_fs("none").await;
    let adapt = Adapt {
        lenient: vec!["/cursor"],
        ..Adapt::default()
    };
    Replay::new("pullOps/cursor-expired", adapt)
        .run(&mut w)
        .await;
}

#[tokio::test]
async fn has_blobs_ok() {
    let mut w = Wire::start();
    w.ready_fs("none").await;
    let (a, _) = put(&mut w, "a.bin", b"content A").await;
    let b = blake3_hex(b"content B, never uploaded");
    let adapt = Adapt {
        replace: vec![(AAAA.into(), a), (BBBB.into(), b)],
        ..Adapt::default()
    };
    Replay::new("hasBlobs/ok", adapt).run(&mut w).await;
}

#[tokio::test]
async fn put_blob_ok() {
    let mut w = Wire::start();
    w.ready_fs("none").await;
    let content = vec![7u8; 4096];
    let path = w.dir.path().join("up.bin");
    std::fs::write(&path, &content).unwrap();
    let hash = blake3_hex(&content);
    let adapt = Adapt {
        replace: vec![
            (
                fixture_path("putBlob/ok", 0),
                path.to_string_lossy().into_owned(),
            ),
            (BBBB.into(), hash.clone()),
        ],
        ..Adapt::default()
    };
    Replay::new("putBlob/ok", adapt).run(&mut w).await;
    let present = w
        .ok("hasBlobs", json!({"remoteId": RID, "hashes": [hash]}))
        .await;
    assert_eq!(present["present"], json!([hash]));
    assert_eq!(std::fs::read(&path).unwrap(), content);
}

#[tokio::test]
async fn get_blob_ok() {
    let mut w = Wire::start();
    w.ready_fs("none").await;
    let content: Vec<u8> = (0..512u32).map(|i| (i % 251) as u8).collect();
    let (hash, _) = put(&mut w, "src.bin", &content).await;
    let down = w.dir.path().join("down");
    std::fs::create_dir_all(&down).unwrap();
    let dest = down.join(&hash);
    let adapt = Adapt {
        replace: vec![
            (
                fixture_path("getBlob/ok", 0),
                dest.to_string_lossy().into_owned(),
            ),
            (AAAA.into(), hash),
        ],
        ..Adapt::default()
    };
    Replay::new("getBlob/ok", adapt).run(&mut w).await;
    assert_eq!(std::fs::read(&dest).unwrap(), content);
}

#[tokio::test]
async fn get_blob_not_found() {
    let mut w = Wire::start();
    w.ready_fs("none").await;
    let down = w.dir.path().join("down");
    std::fs::create_dir_all(&down).unwrap();
    let dest = down.join(AAAA);
    let adapt = Adapt {
        replace: vec![(
            fixture_path("getBlob/not-found", 0),
            dest.to_string_lossy().into_owned(),
        )],
        ..Adapt::default()
    };
    Replay::new("getBlob/not-found", adapt).run(&mut w).await;
    assert!(!dest.exists());
}

#[tokio::test]
async fn remote_cancel() {
    let mut w = Wire::start();
    w.ready_fs("none").await;
    Replay::new("remote-cancel/cancel", Adapt::default())
        .run(&mut w)
        .await;
}

/// Re-serializing a notification's params through the crate's type gives them back.
fn same_shape<T: serde::de::DeserializeOwned + serde::Serialize>(params: &Value) {
    let typed: T = serde_json::from_value(params.clone()).unwrap();
    assert_eq!(&serde_json::to_value(typed).unwrap(), params);
}

#[tokio::test]
async fn remote_notifications_shape() {
    let mut w = Wire::start();
    let mut replay = Replay::new("remote-notifications/notifications", Adapt::default());
    // The handshake is replayed; the sidecar-initiated notifications that follow are ones
    // this store never sends (remoteChanged, statusChanged): their shapes are checked.
    replay.run_to(&mut w, 2).await;
    let rest = steps(&load("remote-notifications/notifications"));
    let methods: Vec<&str> = rest[2..]
        .iter()
        .map(|s| s["expect"]["method"].as_str().unwrap())
        .collect();
    assert_eq!(methods, ["remoteChanged", "statusChanged", "log"]);
    same_shape::<RemoteChanged>(&rest[2]["expect"]["params"]);
    same_shape::<StatusChanged>(&rest[3]["expect"]["params"]);
    same_shape::<LogLine>(&rest[4]["expect"]["params"]);
}
