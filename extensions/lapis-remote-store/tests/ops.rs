//! push_ops / pull_ops on the memory and fs backends, encrypted and plaintext.

mod support;

use lapis_remote_store::{Device, ErrorCode, Limits, OpBatch};
use support::{device, each_store, keys_under};

fn payload(dev: &str, n: u64) -> Vec<u8> {
    format!("ops of {dev} number {n}").into_bytes()
}

#[tokio::test]
async fn round_trip_with_three_devices() {
    for (name, store, _dir) in each_store().await {
        let counts = [("a", 2u64), ("b", 3), ("c", 2)];
        // Push interleaved so order on the remote is not insertion order.
        for round in 1..=3u64 {
            for (dev, count) in counts {
                if round <= count {
                    let seq = store
                        .push_ops(
                            &device(dev),
                            &format!("{dev}-batch-{round}"),
                            &payload(dev, round),
                        )
                        .await
                        .unwrap();
                    assert_eq!(seq, round, "{name}");
                }
            }
        }
        let pulled = store.pull_ops(None).await.unwrap();
        assert!(!pulled.more, "{name}");
        let mut expected = Vec::new();
        for (dev, count) in counts {
            for seq in 1..=count {
                expected.push(OpBatch {
                    device_id: dev.to_owned(),
                    seq,
                    batch_id: format!("{dev}-batch-{seq}"),
                    bytes: payload(dev, seq),
                });
            }
        }
        assert_eq!(pulled.batches, expected, "{name}");
    }
}

#[tokio::test]
async fn re_push_is_idempotent() {
    for (name, store, _dir) in each_store().await {
        let a = device("a");
        assert_eq!(store.push_ops(&a, "b1", b"one").await.unwrap(), 1);
        assert_eq!(store.push_ops(&a, "b2", b"two").await.unwrap(), 2);
        let before = keys_under(store.operator(), "lapis/v1/ops/a/").await.len();
        assert_eq!(before, 2, "{name}");
        assert_eq!(
            store.push_ops(&a, "b1", b"one again").await.unwrap(),
            1,
            "{name}"
        );
        let after = keys_under(store.operator(), "lapis/v1/ops/a/").await.len();
        assert_eq!(after, before, "{name}");
        assert_eq!(
            store.push_ops(&a, "b3", b"three").await.unwrap(),
            3,
            "{name}"
        );
    }
}

#[tokio::test]
async fn cursor_resumes_after_the_last_pull() {
    for (name, store, _dir) in each_store().await {
        for dev in ["a", "b"] {
            for n in 1..=2 {
                store
                    .push_ops(&device(dev), &format!("x{n}"), &payload(dev, n))
                    .await
                    .unwrap();
            }
        }
        let first = store.pull_ops(None).await.unwrap();
        assert_eq!(first.batches.len(), 4, "{name}");
        store.push_ops(&device("b"), "x3", b"b3").await.unwrap();
        store.push_ops(&device("b"), "x4", b"b4").await.unwrap();
        store.push_ops(&device("d"), "x1", b"d1").await.unwrap();
        let second = store.pull_ops(Some(&first.cursor)).await.unwrap();
        let got: Vec<(String, u64)> = second
            .batches
            .iter()
            .map(|b| (b.device_id.clone(), b.seq))
            .collect();
        let want = [("b", 3), ("b", 4), ("d", 1)].map(|(d, s)| (d.to_owned(), s));
        assert_eq!(got, want, "{name}");
        let third = store.pull_ops(Some(&second.cursor)).await.unwrap();
        assert!(third.batches.is_empty() && !third.more, "{name}");
        assert_eq!(third.cursor, second.cursor, "{name}");
    }
}

#[tokio::test]
async fn paging_has_no_gaps_or_duplicates() {
    for (name, store, _dir) in each_store().await {
        let store = store.with_limits(Limits {
            max_pull_batches: 2,
            ..Limits::default()
        });
        for n in 1..=3 {
            store
                .push_ops(&device("a"), &format!("p{n}"), b"a")
                .await
                .unwrap();
        }
        for n in 1..=2 {
            store
                .push_ops(&device("b"), &format!("p{n}"), b"b")
                .await
                .unwrap();
        }
        let mut cursor: Option<String> = None;
        let mut seen = Vec::new();
        let mut mores = Vec::new();
        loop {
            let page = store.pull_ops(cursor.as_deref()).await.unwrap();
            mores.push(page.more);
            seen.extend(page.batches.iter().map(|b| (b.device_id.clone(), b.seq)));
            cursor = Some(page.cursor);
            if !page.more {
                break;
            }
        }
        assert_eq!(mores, [true, true, false], "{name}");
        let want =
            [("a", 1), ("a", 2), ("a", 3), ("b", 1), ("b", 2)].map(|(d, s)| (d.to_owned(), s));
        assert_eq!(seen, want, "{name}");
    }
}

#[tokio::test]
async fn bad_input_is_rejected() {
    for (name, store, _dir) in each_store().await {
        for bad in ["../x", "", &"x".repeat(65)] {
            let err = store.push_ops(&device(bad), "b1", b"x").await.unwrap_err();
            assert_eq!(err.code, ErrorCode::BadRequest, "{name} device {bad:?}");
            let err = store.push_ops(&device("a"), bad, b"x").await.unwrap_err();
            assert_eq!(err.code, ErrorCode::BadRequest, "{name} batch {bad:?}");
        }
        let long_name = Device {
            id: "a".into(),
            name: "n".repeat(257),
        };
        let err = store.push_ops(&long_name, "b1", b"x").await.unwrap_err();
        assert_eq!(err.code, ErrorCode::BadRequest, "{name}");
        let err = store.pull_ops(Some("not a cursor!")).await.unwrap_err();
        assert_eq!(err.code, ErrorCode::BadRequest, "{name}");
    }
}

#[tokio::test]
async fn oversized_batch_is_too_large() {
    for (name, store, _dir) in each_store().await {
        let store = store.with_limits(Limits {
            max_batch_bytes: 8,
            ..Limits::default()
        });
        assert!(store
            .push_ops(&device("a"), "ok", b"12345678")
            .await
            .is_ok());
        let err = store
            .push_ops(&device("a"), "big", b"123456789")
            .await
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::TooLarge, "{name}");
    }
}

#[tokio::test]
async fn encrypted_objects_hide_the_payload() {
    for (name, store, _dir) in each_store().await {
        if !name.ends_with("argon2id") {
            continue;
        }
        let secret = b"very secret op payload";
        store.push_ops(&device("a"), "b1", secret).await.unwrap();
        let op = store.operator();
        let key = "lapis/v1/ops/a/00000000000000000001-b1.json.enc";
        let raw = op.read(key).await.unwrap().to_vec();
        assert!(raw.starts_with(b"LRS1"), "{name}");
        assert!(!raw.windows(secret.len()).any(|w| w == secret), "{name}");
        let record = op
            .read("lapis/v1/devices/a.json.enc")
            .await
            .unwrap()
            .to_vec();
        assert!(record.starts_with(b"LRS1"), "{name}");
        assert!(
            !String::from_utf8_lossy(&record).contains("Device a"),
            "{name}"
        );
        // Moving an op object to another key is detected (the key is the AAD).
        let moved = "lapis/v1/ops/a/00000000000000000002-b2.json.enc";
        op.write(moved, raw).await.unwrap();
        let err = store.pull_ops(None).await.unwrap_err();
        assert_eq!(err.code, ErrorCode::Integrity, "{name}");
    }
}

#[tokio::test]
async fn pull_ops_page_stops_before_a_rejected_batch_without_consuming_it() {
    for (name, store, _dir) in each_store().await {
        for n in 1..=3u64 {
            store
                .push_ops(&device("a"), &format!("p{n}"), &payload("a", n))
                .await
                .unwrap();
        }
        let mut seen = 0;
        let first = store
            .pull_ops_page(None, |_| {
                seen += 1;
                seen <= 1
            })
            .await
            .unwrap();
        assert_eq!(first.batches.len(), 1, "{name}");
        assert!(first.more, "{name}");
        let rest = store
            .pull_ops_page(Some(&first.cursor), |_| true)
            .await
            .unwrap();
        let seqs: Vec<u64> = rest.batches.iter().map(|b| b.seq).collect();
        assert_eq!(seqs, [2, 3], "{name}");
        assert!(!rest.more, "{name}");
    }
}
