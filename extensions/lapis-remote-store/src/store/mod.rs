//! The async store API over one OpenDAL operator: types and the session here; the
//! lifecycle (`init`, `unlock`, `lock`), ops, blobs and status in the submodules.

use std::sync::{Arc, Mutex};

use opendal::{ErrorKind, Operator};

use crate::backend::{load_secrets, resolve_and_build};
use crate::config::{validate_remote_id, EncryptionMode, RemoteConfig};
use crate::crypto::{self, Keys, MasterKey};
use crate::format::Format;
use crate::layout::{format_key, Layout};
use crate::oauth::HostOauthClients;
use crate::secrets::{SecretStore, KEY};
use crate::{Result, StoreError};

mod blobs;
mod lifecycle;
mod ops;
mod status;

pub use status::{status_from_error, Status, StatusState};

/// Size and count limits; see [`Store::with_limits`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub max_blob_bytes: u64,
    pub max_batch_bytes: u64,
    pub max_pull_batches: usize,
    pub max_has_blobs: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_blob_bytes: 256 * 1024 * 1024,
            max_batch_bytes: 16 * 1024 * 1024,
            max_pull_batches: 256,
            max_has_blobs: 1024,
        }
    }
}

/// The pushing device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    pub id: String,
    pub name: String,
}

/// One pushed op batch (plaintext bytes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpBatch {
    pub device_id: String,
    pub seq: u64,
    pub batch_id: String,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullResult {
    pub batches: Vec<OpBatch>,
    pub cursor: String,
    pub more: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PutOutcome {
    Uploaded,
    AlreadyPresent,
}

pub(crate) struct Session {
    pub(crate) layout: Layout,
    pub(crate) keys: Option<Keys>,
}

/// One remote.
pub struct Store {
    op: Operator,
    remote_id: String,
    mode: EncryptionMode,
    secrets: Arc<dyn SecretStore>,
    limits: Limits,
    session: Mutex<Option<Arc<Session>>>,
}

impl Store {
    pub fn new(
        op: Operator,
        remote_id: &str,
        mode: EncryptionMode,
        secrets: Arc<dyn SecretStore>,
    ) -> Result<Self> {
        validate_remote_id(remote_id)?;
        Ok(Self {
            op,
            remote_id: remote_id.to_owned(),
            mode,
            secrets,
            limits: Limits::default(),
            session: Mutex::new(None),
        })
    }

    /// [`Store::from_config_with_clients`] without host OAuth clients.
    pub fn from_config(cfg: &RemoteConfig, secrets: Arc<dyn SecretStore>) -> Result<Self> {
        Self::from_config_with_clients(cfg, secrets, &HostOauthClients::default())
    }

    /// Loads the backend secrets, resolves the OAuth client (the user's override, else the
    /// host's) and builds the operator (no I/O).
    pub fn from_config_with_clients(
        cfg: &RemoteConfig,
        secrets: Arc<dyn SecretStore>,
        host: &HostOauthClients,
    ) -> Result<Self> {
        validate_remote_id(&cfg.remote_id)?;
        let s = load_secrets(secrets.as_ref(), &cfg.remote_id, &cfg.backend)?;
        let op = resolve_and_build(&cfg.backend, &s, host)?;
        Self::new(op, &cfg.remote_id, cfg.encryption, secrets)
    }

    pub fn with_limits(mut self, limits: Limits) -> Self {
        self.limits = limits;
        self
    }

    /// The encryption mode this store was built with.
    pub fn mode(&self) -> EncryptionMode {
        self.mode
    }

    pub fn remote_id(&self) -> &str {
        &self.remote_id
    }

    /// The underlying operator (tests inspect and tamper with raw objects through it).
    pub fn operator(&self) -> &Operator {
        &self.op
    }

    pub(crate) fn set_session(&self, keys: Option<Keys>) -> Arc<Session> {
        let session = Arc::new(Session {
            layout: Layout {
                encrypted: self.mode.is_encrypted(),
            },
            keys,
        });
        if let Ok(mut s) = self.session.lock() {
            *s = Some(session.clone());
        }
        session
    }

    pub(crate) async fn read_format(&self) -> Result<Format> {
        let bytes = self
            .read_optional(format_key())
            .await?
            .ok_or_else(|| StoreError::not_initialized("nothing is set up here yet"))?;
        Format::parse(&bytes, self.mode)
    }

    pub(crate) async fn session(&self) -> Result<Arc<Session>> {
        if let Some(s) = self.session.lock().ok().and_then(|s| s.clone()) {
            return Ok(s);
        }
        let format = self.read_format().await?;
        let keys = match (format.kdf, format.verifier) {
            (Some(_), Some(verifier)) => {
                let stored = self
                    .secrets
                    .get(&self.remote_id, KEY)?
                    .map(zeroize::Zeroizing::new)
                    .ok_or_else(|| StoreError::locked("passphrase needed"))?;
                let keys = Keys::from_master(&MasterKey::from_base64(&stored)?);
                crypto::open(&keys, format_key(), &verifier).map_err(|_| {
                    StoreError::locked("stored key does not match this remote; unlock again")
                })?;
                Some(keys)
            }
            _ => None,
        };
        Ok(self.set_session(keys))
    }

    /// The object bytes, or `None` if it does not exist.
    pub(crate) async fn read_optional(&self, key: &str) -> Result<Option<Vec<u8>>> {
        match self.op.read(key).await {
            Ok(buf) => Ok(Some(buf.to_vec())),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    /// Writes only if absent where the backend supports it; `false` if it already existed.
    pub(crate) async fn write_if_absent(&self, key: &str, bytes: Vec<u8>) -> Result<bool> {
        if !self.op.info().full_capability().write_with_if_not_exists {
            self.op.write(key, bytes).await?;
            return Ok(true);
        }
        match self.op.write_with(key, bytes).if_not_exists(true).await {
            Ok(_) => Ok(true),
            Err(e) if e.kind() == ErrorKind::ConditionNotMatch => Ok(false),
            Err(e) => Err(e.into()),
        }
    }
}

impl Session {
    pub(crate) fn seal_obj(&self, key: &str, bytes: &[u8]) -> Result<Vec<u8>> {
        match &self.keys {
            Some(k) => crypto::seal(k, key, bytes),
            None => Ok(bytes.to_vec()),
        }
    }

    pub(crate) fn open_obj(&self, key: &str, bytes: Vec<u8>) -> Result<Vec<u8>> {
        match &self.keys {
            Some(k) => crypto::open(k, key, &bytes),
            None => Ok(bytes),
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn default_limits_are_pinned() {
        let l = super::Limits::default();
        assert_eq!(l.max_blob_bytes, 268_435_456);
        assert_eq!(l.max_batch_bytes, 16_777_216);
        assert_eq!(l.max_pull_batches, 256);
        assert_eq!(l.max_has_blobs, 1024);
    }
}
