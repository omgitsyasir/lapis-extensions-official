//! `init`, `unlock`, `lock`, `is_initialized` and `probe`.
//!
//! Concurrent `init` on one remote: where the backend supports conditional writes
//! (memory, fs, S3 in OpenDAL 0.57) `format.json` is created with "if not exists", so exactly
//! one device wins and the others join its format. Elsewhere (Google Drive, OneDrive,
//! Dropbox, WebDAV) the device writes, re-reads and compares; if another device's format is
//! there, it joins that one. A window remains on those backends: two writes that land
//! between each other's write and re-read can both see their own bytes, and the later write
//! wins. The device whose format was overwritten then reports `store.locked` ("stored key
//! does not match this remote") on its next operation and has to unlock with the winner's
//! passphrase. Run the first `init` from one device to avoid it.

use opendal::ErrorKind;
use zeroize::Zeroizing;

use super::Store;
use crate::config::EncryptionMode;
use crate::crypto::{self, Keys, MasterKey};
use crate::format::{Format, KdfParams, VERIFIER_PLAINTEXT};
use crate::layout::format_key;
use crate::secrets::KEY;
use crate::{ErrorCode, Result, StoreError};

impl Store {
    /// Whether `format.json` exists (no key needed).
    pub async fn is_initialized(&self) -> Result<bool> {
        Ok(self.read_optional(format_key()).await?.is_some())
    }

    /// Checks reachability and credentials with a non-recursive list of the root (no key
    /// needed). A missing root counts as reachable (it is created on the first write), except
    /// on S3, where it means the bucket does not exist. A root that is a file fails.
    pub async fn probe(&self) -> Result<()> {
        let s3 = self.op.info().scheme() == "s3";
        match self.op.list_with("/").recursive(false).await {
            Ok(_) => {}
            Err(e) if e.kind() == ErrorKind::NotFound && !s3 => {}
            Err(e) => return Err(e.into()),
        }
        // OpenDAL lists a file as an empty folder: check a local root directly.
        let info = self.op.info();
        if info.scheme() == "fs" && std::fs::metadata(info.root()).is_ok_and(|m| !m.is_dir()) {
            return Err(StoreError::config(
                "the storage folder is a file, not a folder",
            ));
        }
        Ok(())
    }

    /// Creates `format.json` (and the key) or joins an existing remote.
    pub async fn init(&self, passphrase: Option<&str>, kdf: KdfParams) -> Result<()> {
        let passphrase = match (self.mode.is_encrypted(), passphrase) {
            (true, Some(p)) => Some(p),
            (true, None) => return Err(StoreError::bad_request("a passphrase is required")),
            (false, None) => None,
            (false, Some(_)) => {
                return Err(StoreError::bad_request(
                    "encryption is none; no passphrase is used",
                ))
            }
        };
        if self.read_optional(format_key()).await?.is_some() {
            return self.join(passphrase).await;
        }
        kdf.check()?;
        let (format, master) = match passphrase {
            None => {
                let format = Format {
                    v: 1,
                    encryption: EncryptionMode::None,
                    kdf: None,
                    verifier: None,
                };
                (format, None)
            }
            Some(p) => {
                let salt = crypto::random::<16>()?;
                let master = derive(p, salt, kdf).await?;
                let keys = Keys::from_master(&master);
                let verifier = crypto::seal(&keys, format_key(), VERIFIER_PLAINTEXT)?;
                let format = Format {
                    v: 1,
                    encryption: self.mode,
                    kdf: Some((kdf, salt)),
                    verifier: Some(verifier),
                };
                (format, Some(master))
            }
        };
        let ours = format.to_json();
        if !self.write_if_absent(format_key(), ours.clone()).await? {
            return self.adopt(passphrase).await;
        }
        if !self.op.info().full_capability().write_with_if_not_exists {
            // No conditional create: check that our write is the one that stuck.
            let now = self.read_optional(format_key()).await?;
            if now.as_deref() != Some(ours.as_slice()) {
                return self.adopt(passphrase).await;
            }
        }
        if let Some(master) = &master {
            let encoded = Zeroizing::new(master.to_base64());
            self.secrets.set(&self.remote_id, KEY, &encoded)?;
        }
        self.set_session(master.as_ref().map(Keys::from_master));
        Ok(())
    }

    /// Joins a format another device created while this one was initializing.
    async fn adopt(&self, passphrase: Option<&str>) -> Result<()> {
        self.join(passphrase).await.map_err(|e| {
            if e.code == ErrorCode::WrongPassphrase {
                StoreError::format_mismatch(
                    "another device initialized this remote at the same time with another passphrase",
                )
            } else {
                e
            }
        })
    }

    async fn join(&self, passphrase: Option<&str>) -> Result<()> {
        match passphrase {
            Some(p) => self.unlock(p).await,
            None => {
                self.read_format().await?;
                self.set_session(None);
                Ok(())
            }
        }
    }

    /// Checks the passphrase against the remote and keeps the derived key.
    pub async fn unlock(&self, passphrase: &str) -> Result<()> {
        let format = self.read_format().await?;
        let (Some((kdf, salt)), Some(verifier)) = (format.kdf, format.verifier) else {
            return Err(StoreError::bad_request("this remote is not encrypted"));
        };
        let master = derive(passphrase, salt, kdf).await?;
        let keys = Keys::from_master(&master);
        crypto::open(&keys, format_key(), &verifier)
            .map_err(|_| StoreError::wrong_passphrase("the passphrase is not correct"))?;
        let encoded = Zeroizing::new(master.to_base64());
        self.secrets.set(&self.remote_id, KEY, &encoded)?;
        self.set_session(Some(keys));
        Ok(())
    }

    /// Forgets the stored key; the next operation reports `store.locked`.
    pub fn lock(&self) -> Result<()> {
        self.secrets.delete(&self.remote_id, KEY)?;
        if let Ok(mut s) = self.session.lock() {
            *s = None;
        }
        Ok(())
    }
}

/// Argon2id on the blocking pool; the passphrase copy is wiped afterwards.
async fn derive(passphrase: &str, salt: [u8; 16], kdf: KdfParams) -> Result<MasterKey> {
    let passphrase = Zeroizing::new(passphrase.to_owned());
    tokio::task::spawn_blocking(move || crypto::derive_master(&passphrase, &salt, &kdf))
        .await
        .map_err(|_| StoreError::io("key derivation task failed"))?
}
