//! The outbox: share registration, layout, idempotence, immutability, pruning and recovery.

mod support;

use lapis_p2p::group::{GroupErrorCode, GroupStore, Limits, PutOutcome, INDEX_PAGE};
use serde_json::{json, Value};
use support::group_world::{blake3_hex, test_limits, World, IDS};

const A: &str = IDS[0];

fn share_files(w: &World, sub: &str) -> Vec<String> {
    let dir = w.data(0).join("group").join("share").join(sub);
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn sync_shares(w: &World) -> Vec<Value> {
    let shares = w.mesh.config(A)["shares"].as_array().unwrap().clone();
    shares
        .into_iter()
        .filter(|s| s["name"] == "lapis-sync")
        .collect()
}

#[test]
fn share_registration_is_idempotent() {
    let mut w = World::bare(1, test_limits());
    w.reopen(0);
    w.reopen(0);
    let shares = sync_shares(&w);
    assert_eq!(shares.len(), 1);
    let root = w.data(0).join("group").join("share");
    assert_eq!(shares[0]["path"], root.to_str().unwrap());
    assert_eq!(shares[0]["allow"], json!([]));
    assert_ne!(shares[0]["allowAllTrusted"], true);
    let adds = w.mesh.calls_of(A, "v1.config.set");
    assert_eq!(adds.len(), 1, "only the first open writes: {adds:?}");
    assert_eq!(adds[0]["path"], "shares.-");
}

#[test]
fn a_foreign_lapis_sync_share_is_a_config_error() {
    let w = World::bare(1, test_limits());
    let mut config = w.mesh.config(A);
    config["shares"] = json!([{"name":"lapis-sync","path":"/elsewhere","allow":[]}]);
    w.mesh.set_config(A, config);
    let node = w.devs[0].node.clone();
    let events = node.events();
    let opened = GroupStore::open(w.config(0), Box::new(node), events, w.clock.clone());
    assert_eq!(opened.err().unwrap().code, GroupErrorCode::Config);
}

#[test]
fn layout_idempotence_and_size_limit() {
    let limits = Limits {
        max_batch_bytes: 8,
        ..test_limits()
    };
    let mut w = World::bare(1, limits);
    for i in 1..=3u64 {
        assert_eq!(w.store(0).push_ops(&format!("b{i}"), b"op").unwrap(), i);
    }
    assert_eq!(
        share_files(&w, "ops"),
        [
            "00000000000000000001-b1.json",
            "00000000000000000002-b2.json",
            "00000000000000000003-b3.json"
        ]
    );
    assert_eq!(
        share_files(&w, "heads"),
        ["00000000000000000002.json", "00000000000000000003.json"]
    );
    assert!(share_files(&w, "index").is_empty() && share_files(&w, "blobidx").is_empty());

    let before = w.share_snapshot(0);
    assert_eq!(w.store(0).push_ops("b2", b"op").unwrap(), 2);
    assert_eq!(w.share_snapshot(0), before, "a re-push writes nothing");
    let err = w.store(0).push_ops("big", b"123456789").unwrap_err();
    assert_eq!(err.code, GroupErrorCode::TooLarge);
    assert_eq!(
        w.store(0).push_ops("bad id", b"x").unwrap_err().code,
        GroupErrorCode::BadRequest
    );
}

#[test]
fn a_full_page_is_written_once() {
    let mut w = World::bare(1, test_limits());
    for i in 1..=INDEX_PAGE + 1 {
        w.store(0).push_ops(&format!("b{i}"), b"x").unwrap();
    }
    assert_eq!(share_files(&w, "index"), ["00000000000000000000.json"]);
    let root = w.data(0).join("group").join("share");
    let page: Value = serde_json::from_slice(
        &std::fs::read(root.join("index/00000000000000000000.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(page["ops"].as_array().unwrap().len() as u64, INDEX_PAGE);
    assert_eq!(page["ops"][0]["blake3"], blake3_hex(b"x"));
    let head: Value = serde_json::from_slice(
        &std::fs::read(root.join("heads/00000000000000000257.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(
        (head["pages"].as_u64(), head["ops"][0]["seq"].as_u64()),
        (Some(1), Some(257))
    );
}

#[test]
fn share_files_are_never_rewritten() {
    let mut w = World::bare(1, test_limits());
    let blob_src = w.data(0).join("blob.bin");
    std::fs::write(&blob_src, b"blob bytes").unwrap();
    let hash = blake3_hex(b"blob bytes");
    let mut seen = w.share_snapshot(0);
    let mut check = |w: &World| {
        let now = w.share_snapshot(0);
        for (path, meta) in &now {
            assert!(!path.ends_with(".tmp"), "temp file in share: {path}");
            if let Some(old) = seen.get(path) {
                assert_eq!(old, meta, "{path} changed");
            }
        }
        seen = now;
    };
    for i in 1..=5 {
        w.store(0)
            .push_ops(&format!("b{i}"), format!("op {i}").as_bytes())
            .unwrap();
        check(&w);
        if i == 2 {
            assert_eq!(
                w.store(0).put_blob(&hash, &blob_src).unwrap(),
                PutOutcome::Uploaded
            );
            assert_eq!(
                w.store(0).put_blob(&hash, &blob_src).unwrap(),
                PutOutcome::AlreadyPresent
            );
            check(&w);
        }
    }
    assert_eq!(share_files(&w, "blobidx"), ["00000000000000000001.json"]);
    // Pruning keeps the newest keep_heads heads.
    assert_eq!(
        share_files(&w, "heads"),
        ["00000000000000000004.json", "00000000000000000005.json"]
    );
    let wrong = "0".repeat(64);
    assert_eq!(
        w.store(0).put_blob(&wrong, &blob_src).unwrap_err().code,
        GroupErrorCode::Integrity
    );
}

#[test]
fn a_missing_head_is_rewritten_on_open() {
    let mut w = World::bare(1, test_limits());
    let blob_src = w.data(0).join("blob.bin");
    std::fs::write(&blob_src, b"b").unwrap();
    w.store(0).push_ops("b1", b"1").unwrap();
    w.store(0).put_blob(&blake3_hex(b"b"), &blob_src).unwrap();
    w.store(0).push_ops("b2", b"2").unwrap();
    let root = w.data(0).join("group");
    let head = root.join("share/heads/00000000000000000002.json");
    std::fs::remove_file(&head).unwrap();
    let outbox = root.join("outbox.json");
    let mut state: Value = serde_json::from_slice(&std::fs::read(&outbox).unwrap()).unwrap();
    state["pendingBlobs"] = json!([]);
    std::fs::write(&outbox, serde_json::to_vec(&state).unwrap()).unwrap();

    w.reopen(0);
    let rewritten: Value = serde_json::from_slice(&std::fs::read(&head).unwrap()).unwrap();
    assert_eq!(rewritten["seq"], 2);
    assert_eq!(rewritten["blobIndex"], 1);
    assert_eq!(rewritten["ops"].as_array().unwrap().len(), 2);
    assert_eq!(w.store(0).push_ops("b3", b"3").unwrap(), 3);
}
