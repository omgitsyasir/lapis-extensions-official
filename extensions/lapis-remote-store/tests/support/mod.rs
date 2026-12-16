//! Shared offline helpers: memory and temp-dir operators only, never the network.
#![allow(dead_code)]

pub mod fixture;
pub mod wire;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use lapis_remote_store::backend::{build_operator, BackendSecrets};
use lapis_remote_store::{
    BackendConfig, Device, EncryptionMode, KdfParams, MemorySecretStore, Store,
};
use opendal::Operator;

pub const FAST: KdfParams = KdfParams {
    m_kib: 8,
    t: 1,
    p: 1,
};
pub const PASS: &str = "correct horse battery staple";
pub const REMOTE: &str = "remote-1";

pub fn memory_op() -> Operator {
    build_operator(&BackendConfig::Memory, &BackendSecrets::default(), None).unwrap()
}

pub fn fs_op(dir: &tempfile::TempDir) -> Operator {
    let root = dir.path().to_string_lossy().into_owned();
    build_operator(
        &BackendConfig::Fs { root },
        &BackendSecrets::default(),
        None,
    )
    .unwrap()
}

pub fn modes() -> [EncryptionMode; 2] {
    [
        EncryptionMode::XChaCha20Poly1305Argon2id,
        EncryptionMode::None,
    ]
}

/// An initialized store with its secrets.
pub async fn store(op: Operator, mode: EncryptionMode) -> (Store, Arc<MemorySecretStore>) {
    let secrets = Arc::new(MemorySecretStore::default());
    let store = Store::new(op, REMOTE, mode, secrets.clone()).unwrap();
    let pass = mode.is_encrypted().then_some(PASS);
    store.init(pass, FAST).await.unwrap();
    (store, secrets)
}

/// A second, uninitialized handle on the same operator with fresh secrets.
pub fn fresh(op: &Operator, mode: EncryptionMode) -> (Store, Arc<MemorySecretStore>) {
    let secrets = Arc::new(MemorySecretStore::default());
    let store = Store::new(op.clone(), REMOTE, mode, secrets.clone()).unwrap();
    (store, secrets)
}

/// For each backend (memory, fs in a temp dir) and mode: a fresh initialized store.
pub async fn each_store() -> Vec<(String, Store, Option<tempfile::TempDir>)> {
    let mut out = Vec::new();
    for mode in modes() {
        let (s, _) = store(memory_op(), mode).await;
        out.push((format!("memory/{}", mode.as_str()), s, None));
        let dir = tempfile::tempdir().unwrap();
        let (s, _) = store(fs_op(&dir), mode).await;
        out.push((format!("fs/{}", mode.as_str()), s, Some(dir)));
    }
    out
}

pub fn device(id: &str) -> Device {
    Device {
        id: id.to_owned(),
        name: format!("Device {id}"),
    }
}

pub fn write_file(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

/// Every file key under `prefix`, recursively.
pub async fn keys_under(op: &Operator, prefix: &str) -> Vec<String> {
    let entries = op
        .list_with(prefix)
        .recursive(true)
        .await
        .unwrap_or_default();
    entries
        .into_iter()
        .map(|e| e.path().to_owned())
        .filter(|p| !p.ends_with('/'))
        .collect()
}
