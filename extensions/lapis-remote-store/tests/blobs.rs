//! put_blob / get_blob / has_blobs on the memory and fs backends.

mod support;

use std::path::PathBuf;

use lapis_remote_store::crypto::blake3_hex;
use lapis_remote_store::{EncryptionMode, ErrorCode, Limits, PutOutcome};
use support::{each_store, keys_under, memory_op, store, write_file};

#[tokio::test]
async fn put_get_has_round_trip() {
    for (name, store, _dir) in each_store().await {
        let tmp = tempfile::tempdir().unwrap();
        let content = format!("blob content for {name}").into_bytes();
        let hash = blake3_hex(&content);
        let src = write_file(tmp.path(), "src.bin", &content);
        assert_eq!(
            store.put_blob(&hash, &src).await.unwrap(),
            PutOutcome::Uploaded
        );
        assert_eq!(
            store.put_blob(&hash, &src).await.unwrap(),
            PutOutcome::AlreadyPresent,
            "{name}"
        );
        let dest = tmp.path().join("out.bin");
        let n = store.get_blob(&hash, &dest).await.unwrap();
        assert_eq!(n, content.len() as u64, "{name}");
        assert_eq!(std::fs::read(&dest).unwrap(), content, "{name}");
        let leftovers: Vec<_> = std::fs::read_dir(tmp.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .filter(|n| n.ends_with(".lrs-tmp"))
            .collect();
        assert!(leftovers.is_empty(), "{name}: {leftovers:?}");
        let unknown = blake3_hex(b"never uploaded");
        let has = store
            .has_blobs(&[hash.clone(), unknown, hash.clone()])
            .await
            .unwrap();
        assert_eq!(has, [hash], "{name}");
    }
}

#[tokio::test]
async fn wrong_hash_is_rejected_before_upload() {
    for (name, store, _dir) in each_store().await {
        let tmp = tempfile::tempdir().unwrap();
        let src = write_file(tmp.path(), "src.bin", b"actual content");
        let err = store
            .put_blob(&blake3_hex(b"other content"), &src)
            .await
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::Integrity, "{name}");
        assert!(keys_under(store.operator(), "lapis/v1/blobs/")
            .await
            .is_empty());
    }
}

#[tokio::test]
async fn tampered_objects_fail_integrity() {
    for (name, store, _dir) in each_store().await {
        let tmp = tempfile::tempdir().unwrap();
        let content = b"some bytes worth protecting".to_vec();
        let hash = blake3_hex(&content);
        let src = write_file(tmp.path(), "src.bin", &content);
        store.put_blob(&hash, &src).await.unwrap();
        let keys = keys_under(store.operator(), "lapis/v1/blobs/").await;
        assert_eq!(keys.len(), 1, "{name}");
        let mut raw = store.operator().read(&keys[0]).await.unwrap().to_vec();
        // After the 28-byte header in encrypted mode; anywhere in plaintext mode.
        let at = if name.ends_with("none") { 0 } else { 28 };
        raw[at] ^= 0x01;
        store.operator().write(&keys[0], raw).await.unwrap();
        let dest = tmp.path().join("out.bin");
        let err = store.get_blob(&hash, &dest).await.unwrap_err();
        assert_eq!(err.code, ErrorCode::Integrity, "{name}");
        assert!(!dest.exists(), "{name}");
    }
}

#[tokio::test]
async fn blob_names_hide_hashes_when_encrypted() {
    for (name, store, _dir) in each_store().await {
        let tmp = tempfile::tempdir().unwrap();
        let content = b"name me".to_vec();
        let hash = blake3_hex(&content);
        store
            .put_blob(&hash, &write_file(tmp.path(), "a", &content))
            .await
            .unwrap();
        let keys = keys_under(store.operator(), "lapis/v1/blobs/").await;
        assert_eq!(keys.len(), 1, "{name}");
        let key = &keys[0];
        if name.ends_with("none") {
            assert_eq!(
                key,
                &format!("lapis/v1/blobs/{}/{hash}", &hash[..2]),
                "{name}"
            );
        } else {
            assert!(!key.contains(&hash), "{name}");
            let parts: Vec<&str> = key.rsplitn(3, '/').collect();
            let (blob, shard) = (parts[0], parts[1]);
            assert!(lapis_remote_store::layout::is_hash(blob), "{name}");
            assert_eq!(shard, &blob[..2], "{name}");
        }
    }
}

#[tokio::test]
async fn size_caps_apply_both_ways() {
    for (name, store, _dir) in each_store().await {
        let store = store.with_limits(Limits {
            max_blob_bytes: 1024,
            ..Limits::default()
        });
        let tmp = tempfile::tempdir().unwrap();
        let big = vec![7u8; 1025];
        let src = write_file(tmp.path(), "big.bin", &big);
        let err = store.put_blob(&blake3_hex(&big), &src).await.unwrap_err();
        assert_eq!(err.code, ErrorCode::TooLarge, "{name}");
    }
    // An object placed on the remote directly, larger than the limit.
    let (store, _) = store(memory_op(), EncryptionMode::None).await;
    let store = store.with_limits(Limits {
        max_blob_bytes: 1024,
        ..Limits::default()
    });
    let big = vec![9u8; 2048];
    let hash = blake3_hex(&big);
    let key = format!("lapis/v1/blobs/{}/{hash}", &hash[..2]);
    store.operator().write(&key, big).await.unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let err = store
        .get_blob(&hash, &tmp.path().join("out.bin"))
        .await
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::TooLarge);
}

#[tokio::test]
async fn bad_requests_and_missing_blobs() {
    for (name, store, _dir) in each_store().await {
        let tmp = tempfile::tempdir().unwrap();
        let dest = tmp.path().join("out.bin");
        let absent = blake3_hex(b"absent");
        let err = store.get_blob(&absent, &dest).await.unwrap_err();
        assert_eq!(err.code, ErrorCode::NotFound, "{name}");
        let err = store.get_blob("XYZ", &dest).await.unwrap_err();
        assert_eq!(err.code, ErrorCode::BadRequest, "{name}");
        let err = store.has_blobs(&["XYZ".to_owned()]).await.unwrap_err();
        assert_eq!(err.code, ErrorCode::BadRequest, "{name}");
        let err = store
            .get_blob(&absent, &PathBuf::from("relative/out.bin"))
            .await
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::BadRequest, "{name}");
        let too_many = vec![absent; 1025];
        let err = store.has_blobs(&too_many).await.unwrap_err();
        assert_eq!(err.code, ErrorCode::BadRequest, "{name}");
    }
}

#[tokio::test]
async fn has_blobs_checks_many_concurrently_in_input_order() {
    let (store, _) = store(memory_op(), EncryptionMode::None).await;
    let tmp = tempfile::tempdir().unwrap();
    let mut asked = Vec::new();
    let mut want = Vec::new();
    for i in 0..40u32 {
        let content = format!("blob {i}").into_bytes();
        let hash = blake3_hex(&content);
        if i % 3 == 0 {
            let src = write_file(tmp.path(), &format!("{i}.bin"), &content);
            store.put_blob(&hash, &src).await.unwrap();
            want.push(hash.clone());
        }
        asked.push(hash);
    }
    asked.reverse();
    want.reverse();
    let mut with_dups = asked.clone();
    with_dups.extend(asked.iter().take(5).cloned());
    assert_eq!(store.has_blobs(&with_dups).await.unwrap(), want);
}

#[tokio::test]
async fn get_blob_cancellable_with_a_set_flag_never_writes() {
    let (store, _) = store(memory_op(), EncryptionMode::None).await;
    let tmp = tempfile::tempdir().unwrap();
    let content = b"cancel me".to_vec();
    let hash = blake3_hex(&content);
    let src = write_file(tmp.path(), "src.bin", &content);
    store.put_blob(&hash, &src).await.unwrap();
    let dest = tmp.path().join("out.bin");
    let flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let err = store
        .get_blob_cancellable(&hash, &dest, flag)
        .await
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::Io);
    assert!(!dest.exists());
    let flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let n = store
        .get_blob_cancellable(&hash, &dest, flag)
        .await
        .unwrap();
    assert_eq!(n, content.len() as u64);
}
