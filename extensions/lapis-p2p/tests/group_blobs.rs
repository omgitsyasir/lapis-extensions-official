//! Blobs: publishing, has/get, integrity, offline holders and stale-pull cancellation.

mod support;

use std::time::Duration;

use lapis_p2p::group::{GroupErrorCode, PutOutcome};
use serde_json::json;
use support::group_world::{blake3_hex, test_limits, World, IDS};

const A: &str = IDS[0];
const B: &str = IDS[1];
const BYTES: &[u8] = b"a save file, more or less";

/// A puts the blob and publishes it with a push; B learns the index.
fn published() -> (World, String) {
    let mut w = World::new(2, test_limits());
    let src = w.data(0).join("save.bin");
    std::fs::write(&src, BYTES).unwrap();
    let hash = blake3_hex(BYTES);
    assert_eq!(
        w.store(0).put_blob(&hash, &src).unwrap(),
        PutOutcome::Uploaded
    );
    w.store(0).push_ops("b1", b"refers to the blob").unwrap();
    w.settle(30);
    (w, hash)
}

fn blob_path(w: &World, i: usize, hash: &str) -> std::path::PathBuf {
    w.data(i)
        .join("group/share/blobs")
        .join(&hash[..2])
        .join(hash)
}

#[test]
fn a_published_blob_is_listed_pulled_and_reshared() {
    let (mut w, hash) = published();
    let other = "f".repeat(64);
    let listed = w
        .store(1)
        .has_blobs(&[other, hash.clone(), hash.clone()])
        .unwrap();
    assert_eq!(listed, std::slice::from_ref(&hash));

    let dest = w.data(1).join("out").join("save.bin");
    let first = w.store(1).get_blob(&hash, &dest).unwrap_err();
    assert_eq!(first.code, GroupErrorCode::Pending);
    assert_eq!(
        w.store(1).get_blob(&hash, &dest).unwrap_err().code,
        GroupErrorCode::Pending
    );
    let report = w.store(1).pass().unwrap();
    assert_eq!(report.blobs_admitted, 1);
    assert_eq!(
        w.store(1).get_blob(&hash, &dest).unwrap(),
        BYTES.len() as u64
    );
    assert_eq!(std::fs::read(&dest).unwrap(), BYTES);
    assert!(blob_path(&w, 1, &hash).is_file(), "admitted into B's share");

    let share = format!("lapis-sync/blobs/{}/{hash}", &hash[..2]);
    let pulls = w.mesh.calls_of(B, "v1.transfer.pull");
    let pull = pulls.iter().find(|p| p["share"] == share.as_str()).unwrap();
    assert_eq!(pull["autoSources"], json!(true));
    let meta_pull = pulls.iter().find(|p| p["share"] != share.as_str()).unwrap();
    assert!(meta_pull.get("autoSources").is_none());
}

#[test]
fn a_corrupted_blob_is_rejected() {
    let (mut w, hash) = published();
    // A bad sender: the shared file no longer matches its name.
    std::fs::write(blob_path(&w, 0, &hash), b"something else").unwrap();
    let dest = w.data(1).join("save.bin");
    assert_eq!(
        w.store(1).get_blob(&hash, &dest).unwrap_err().code,
        GroupErrorCode::Pending
    );
    let report = w.store(1).pass().unwrap();
    assert_eq!(report.blobs_admitted, 0);
    let err = w.store(1).get_blob(&hash, &dest).unwrap_err();
    assert_eq!(err.code, GroupErrorCode::Integrity);
    assert!(!dest.exists());
    assert!(!blob_path(&w, 1, &hash).exists(), "nothing admitted");
    assert!(!w.data(1).join("group/blob-incoming").join(&hash).exists());
}

#[test]
fn wrong_unknown_and_offline_blobs() {
    let (mut w, hash) = published();
    let src = w.data(0).join("save.bin");
    let wrong = "0".repeat(64);
    assert_eq!(
        w.store(0).put_blob(&wrong, &src).unwrap_err().code,
        GroupErrorCode::Integrity
    );
    let dest = w.data(1).join("x.bin");
    let unknown = w.store(1).get_blob(&"e".repeat(64), &dest).unwrap_err();
    assert_eq!(unknown.code, GroupErrorCode::NotFound);
    assert_eq!(
        w.store(1).get_blob("not-a-hash", &dest).unwrap_err().code,
        GroupErrorCode::BadRequest
    );
    w.mesh.link(A, B, false);
    let offline = w.store(1).get_blob(&hash, &dest).unwrap_err();
    assert_eq!(offline.code, GroupErrorCode::PeerOffline);
    // A holds it locally.
    let local = w.data(0).join("copy.bin");
    assert_eq!(
        w.store(0).get_blob(&hash, &local).unwrap(),
        BYTES.len() as u64
    );
}

#[test]
fn stale_pulls_are_cancelled_and_retried() {
    let mut w = World::new(2, test_limits());
    w.mesh.hold_pulls(A, true);
    w.store(0).push_ops("b1", b"one").unwrap();
    w.store(1).pass().unwrap();
    let held = w.mesh.lock().dev(B).transfers.last().unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(w.store(1).status().members[0].pending_pulls, 1);
    w.store(1).pass().unwrap();
    assert!(w.mesh.calls_of(B, "v1.transfer.cancel").is_empty());

    w.clock.advance(Duration::from_secs(6));
    let report = w.store(1).pass().unwrap();
    assert_eq!(report.pulls_cancelled, 1);
    assert_eq!(
        w.mesh.calls_of(B, "v1.transfer.cancel"),
        [json!({"id": held})]
    );
    let state: serde_json::Value = serde_json::from_slice(
        &std::fs::read(w.data(1).join("group/peers").join(A).join("state.json")).unwrap(),
    )
    .unwrap();
    let pending = state["pending"].as_array().unwrap();
    assert!(
        pending.iter().all(|p| p["id"] != held.as_str()),
        "{pending:?}"
    );

    w.mesh.hold_pulls(A, false);
    w.clock.advance(Duration::from_secs(6));
    w.settle(30);
    let got = w.store(1).pull_ops(None).unwrap();
    assert_eq!(got.batches.len(), 1);
    assert_eq!(got.batches[0].bytes, b"one");
}
