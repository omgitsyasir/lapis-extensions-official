//! unlock / lock / status on the wire: the create matrix, unencrypted set-up, an unreachable
//! keychain, and a remote whose secret is missing. Passphrases never reach the logs.

mod support;

use std::sync::Arc;

use lapis_remote_store::MemorySecretStore;
use serde_json::{json, Value};
use support::wire::{FailingSecretStore, Wire, RID};

const PASS: &str = "a passphrase only the user knows";

fn unlock(passphrase: &str, create: bool) -> Value {
    json!({"remoteId": RID, "passphrase": passphrase, "create": create})
}

async fn status(w: &mut Wire) -> Value {
    w.ok("status", json!({"remoteId": RID})).await
}

fn state_code_action(st: &Value) -> (String, String, String) {
    let s = |k: &str| st[k].as_str().unwrap_or("").to_owned();
    (s("state"), s("code"), s("action"))
}

fn triple(a: &str, b: &str, c: &str) -> (String, String, String) {
    (a.to_owned(), b.to_owned(), c.to_owned())
}

#[tokio::test]
async fn encrypted_create_unlock_lock_matrix() {
    let mut w = Wire::start();
    w.ready_fs("xchacha20poly1305-argon2id").await;
    let st = status(&mut w).await;
    assert_eq!(
        state_code_action(&st),
        triple("locked", "remote.not-initialized", "create")
    );
    assert_eq!(
        w.err_code("unlock", unlock(PASS, false)).await,
        "remote.not-initialized"
    );
    assert_eq!(w.ok("unlock", unlock(PASS, true)).await, json!({}));
    assert_eq!(status(&mut w).await, json!({"state": "ok"}));
    assert_eq!(
        w.err_code("unlock", unlock(PASS, true)).await,
        "remote.already-initialized"
    );
    assert_eq!(
        w.err_code("unlock", unlock("wrong", false)).await,
        "remote.wrong-passphrase"
    );
    w.ok("lock", json!({"remoteId": RID})).await;
    let st = status(&mut w).await;
    assert_eq!(
        state_code_action(&st),
        triple("locked", "remote.locked", "unlock")
    );
    w.ok("unlock", unlock(PASS, false)).await;
    assert_eq!(status(&mut w).await, json!({"state": "ok"}));
    assert!(!w.log_text().contains(PASS));
    w.shutdown().await;
    assert!(w.lines.iter().all(|l| !l.contains(PASS)));
}

#[tokio::test]
async fn unencrypted_remote_is_set_up_by_the_first_status() {
    let mut w = Wire::start();
    w.init(json!({})).await;
    let root = w.fs_root("plain");
    w.configure(json!({"backend": "fs", "root": root, "encryption": "none"}))
        .await;
    assert_eq!(
        w.err_code("unlock", unlock("", false)).await,
        "remote.not-initialized"
    );
    assert_eq!(status(&mut w).await, json!({"state": "ok"}));
    assert!(std::path::Path::new(&root)
        .join("lapis/v1/format.json")
        .is_file());
    assert_eq!(
        w.err_code("unlock", unlock("ignored", true)).await,
        "remote.already-initialized"
    );
    assert_eq!(w.ok("unlock", unlock("ignored", false)).await, json!({}));
}

#[tokio::test]
async fn unreachable_keychain_is_an_error_not_locked() {
    let memory = Arc::new(MemorySecretStore::default());
    let mut w = Wire::start_with(Arc::new(FailingSecretStore), memory);
    w.init(json!({})).await;
    let root = w.fs_root("enc");
    w.configure(json!({"backend": "fs", "root": root})).await;
    let code = w.err_code("unlock", unlock(PASS, true)).await;
    assert_eq!(code, "remote.secret-store-unavailable");
    let st = status(&mut w).await;
    assert_eq!(st["state"], "error", "{st}");
    assert_eq!(st["code"], "remote.secret-store-unavailable");
    let code = w.err_code("forget", json!({"remoteId": RID})).await;
    assert_eq!(code, "remote.secret-store-unavailable");
}

#[tokio::test]
async fn s3_without_its_secret_is_auth_required_with_edit_config() {
    let mut w = Wire::start();
    w.init(json!({})).await;
    w.configure(
        json!({"backend": "s3", "bucket": "b", "region": "auto", "accessKeyId": "AKIDEXAMPLE",
        "endpoint": "https://s3.example.test"}),
    )
    .await;
    let st = status(&mut w).await;
    assert_eq!(
        state_code_action(&st),
        triple("authRequired", "remote.auth-required", "editConfig")
    );
    let t = w.ok("test", json!({"remoteId": RID})).await;
    assert_eq!(t["ok"], false);
    assert!(t["message"].is_string());
    w.ok("lock", json!({"remoteId": RID})).await;
}
