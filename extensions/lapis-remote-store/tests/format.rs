//! init / unlock / lock, format.json checks and status, on the memory backend.

mod support;

use lapis_remote_store::{EncryptionMode, ErrorCode, SecretStore, StatusState};
use serde_json::Value;
use support::{device, fresh, memory_op, store, FAST, PASS, REMOTE};

const ENC: EncryptionMode = EncryptionMode::XChaCha20Poly1305Argon2id;
const NONE: EncryptionMode = EncryptionMode::None;

async fn format_json(op: &opendal::Operator) -> Value {
    let raw = op.read("lapis/v1/format.json").await.unwrap().to_vec();
    serde_json::from_slice(&raw).unwrap()
}

#[tokio::test]
async fn init_writes_plaintext_format() {
    let (s, _) = store(memory_op(), ENC).await;
    let f = format_json(s.operator()).await;
    assert_eq!(f["v"], 1);
    assert_eq!(f["encryption"], "xchacha20poly1305-argon2id");
    assert_eq!(
        (
            f["kdf"]["m"].clone(),
            f["kdf"]["t"].clone(),
            f["kdf"]["p"].clone()
        ),
        (8.into(), 1.into(), 1.into())
    );
    assert!(f["kdf"]["salt"].is_string() && f["verifier"].is_string());
    let (s, _) = store(memory_op(), NONE).await;
    assert_eq!(
        format_json(s.operator()).await,
        serde_json::json!({"v": 1, "encryption": "none"})
    );
}

#[tokio::test]
async fn wrong_passphrase_then_right_one() {
    let (first, _) = store(memory_op(), ENC).await;
    first.push_ops(&device("a"), "b1", b"hello").await.unwrap();
    let (second, _) = fresh(first.operator(), ENC);
    let err = second.unlock("wrong").await.unwrap_err();
    assert_eq!(err.code, ErrorCode::WrongPassphrase);
    second.unlock(PASS).await.unwrap();
    let pulled = second.pull_ops(None).await.unwrap();
    assert_eq!(pulled.batches[0].bytes, b"hello");
    second.push_ops(&device("b"), "b1", b"x").await.unwrap();
}

#[tokio::test]
async fn locked_without_key_and_after_lock() {
    let (first, secrets) = store(memory_op(), ENC).await;
    let (second, _) = fresh(first.operator(), ENC);
    let err = second.push_ops(&device("a"), "b1", b"x").await.unwrap_err();
    assert_eq!(err.code, ErrorCode::Locked);
    first.push_ops(&device("a"), "b1", b"x").await.unwrap();
    first.lock().unwrap();
    assert!(!secrets.contains("remote-1/key"));
    let err = first.pull_ops(None).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::Locked);
}

#[tokio::test]
async fn format_mismatches() {
    let (enc, _) = store(memory_op(), ENC).await;
    let (plain_view, _) = fresh(enc.operator(), NONE);
    let err = plain_view.pull_ops(None).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::FormatMismatch);
    let err = plain_view.init(None, FAST).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::FormatMismatch);

    let (plain, _) = store(memory_op(), NONE).await;
    let (enc_view, _) = fresh(plain.operator(), ENC);
    let err = enc_view.unlock(PASS).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::FormatMismatch);

    let op = memory_op();
    let (s, _) = fresh(&op, NONE);
    op.write(
        "lapis/v1/format.json",
        br#"{"v":2,"encryption":"none"}"#.to_vec(),
    )
    .await
    .unwrap();
    assert_eq!(
        s.pull_ops(None).await.unwrap_err().code,
        ErrorCode::FormatMismatch
    );

    let (enc, _) = store(memory_op(), ENC).await;
    let mut f = format_json(enc.operator()).await;
    f["kdf"]["m"] = 2_000_000.into();
    let op = enc.operator().clone();
    op.write("lapis/v1/format.json", serde_json::to_vec(&f).unwrap())
        .await
        .unwrap();
    let (s, _) = fresh(&op, ENC);
    assert_eq!(
        s.unlock(PASS).await.unwrap_err().code,
        ErrorCode::FormatMismatch
    );
}

#[tokio::test]
async fn uninitialized_remote_is_not_initialized() {
    for mode in [ENC, NONE] {
        let (s, _) = fresh(&memory_op(), mode);
        let err = s.push_ops(&device("a"), "b1", b"x").await.unwrap_err();
        assert_eq!(err.code, ErrorCode::NotInitialized);
    }
}

#[tokio::test]
async fn init_twice_keeps_the_salt_and_needs_the_passphrase() {
    let (s, _) = store(memory_op(), ENC).await;
    let salt = format_json(s.operator()).await["kdf"]["salt"].clone();
    s.init(Some(PASS), FAST).await.unwrap();
    assert_eq!(format_json(s.operator()).await["kdf"]["salt"], salt);
    let (other, _) = fresh(s.operator(), ENC);
    let err = other.init(Some("not it"), FAST).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::WrongPassphrase);
    assert_eq!(
        s.init(None, FAST).await.unwrap_err().code,
        ErrorCode::BadRequest
    );
    let (plain, _) = store(memory_op(), NONE).await;
    plain.init(None, FAST).await.unwrap();
    assert_eq!(
        plain.init(Some(PASS), FAST).await.unwrap_err().code,
        ErrorCode::BadRequest
    );
}

#[tokio::test]
async fn the_key_not_the_passphrase_is_stored() {
    let (_s, secrets) = store(memory_op(), ENC).await;
    assert_eq!(secrets.len(), 1);
    assert!(secrets.contains("remote-1/key"));
    let key = secrets.get(REMOTE, "key").unwrap().unwrap();
    assert_ne!(key, PASS);
    assert!(!key.contains(PASS));
}

#[tokio::test]
async fn status_reports_each_state() {
    let (s, _) = store(memory_op(), ENC).await;
    let ok = s.status().await;
    assert_eq!(ok.state, StatusState::Ok);
    assert_eq!(
        serde_json::to_value(&ok).unwrap(),
        serde_json::json!({"state": "ok"})
    );

    let (locked, _) = fresh(s.operator(), ENC);
    let st = locked.status().await;
    assert_eq!(st.state, StatusState::Locked);
    let json = serde_json::to_value(&st).unwrap();
    assert_eq!(json["state"], "locked");
    assert_eq!(json["code"], "store.locked");
    assert!(json.get("usedBytes").is_none() && json.get("quotaBytes").is_none());

    let (mismatch, _) = fresh(s.operator(), NONE);
    let st = mismatch.status().await;
    assert_eq!(st.state, StatusState::Error);
    assert_eq!(st.code, Some("store.format-mismatch"));
    assert_eq!(serde_json::to_value(&st).unwrap()["state"], "error");

    let (empty, _) = fresh(&memory_op(), ENC);
    let st = empty.status().await;
    assert_eq!(
        (st.state, st.code),
        (StatusState::Error, Some("store.not-initialized"))
    );
}

#[tokio::test]
async fn concurrent_init_has_one_winner() {
    let op = memory_op();
    let (a, _) = fresh(&op, ENC);
    let (b, _) = fresh(&op, ENC);
    let (ra, rb) = tokio::join!(a.init(Some(PASS), FAST), b.init(Some("other pass"), FAST));
    // Exactly one format wins; the loser either finds it already written (wrong
    // passphrase) or loses the conditional create (format mismatch).
    let results = [ra, rb];
    assert_eq!(
        results.iter().filter(|r| r.is_ok()).count(),
        1,
        "{results:?}"
    );
    let err = results.iter().find_map(|r| r.clone().err()).unwrap();
    assert!(
        matches!(
            err.code,
            ErrorCode::WrongPassphrase | ErrorCode::FormatMismatch
        ),
        "{err:?}"
    );
    // Same passphrase: both end up unlocked on one format.
    let op = memory_op();
    let (a, _) = fresh(&op, ENC);
    let (b, _) = fresh(&op, ENC);
    let (ra, rb) = tokio::join!(a.init(Some(PASS), FAST), b.init(Some(PASS), FAST));
    ra.unwrap();
    rb.unwrap();
    a.push_ops(&device("a"), "b1", b"x").await.unwrap();
    assert_eq!(b.pull_ops(None).await.unwrap().batches.len(), 1);
}
