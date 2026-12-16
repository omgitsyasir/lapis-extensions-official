//! The secret store a wire instance's [`Store`](crate::Store) sees: the engine-held instance
//! secrets (`configure.secrets`) answer for the S3 secret key, the WebDAV password and the
//! user's OAuth client secret, and are never written anywhere; every other name (the derived
//! key, the refresh token, the OAuth client id) goes to the sidecar's own store (the OS
//! keychain in production).

use std::sync::Arc;

use super::config::EngineSecrets;
use crate::secrets::{SecretStore, CLIENT_SECRET, S3_SECRET_KEY, WEBDAV_PASSWORD};
use crate::{Result, StoreError};

fn engine_held(name: &str) -> bool {
    matches!(name, S3_SECRET_KEY | WEBDAV_PASSWORD | CLIENT_SECRET)
}

/// Engine secrets of one instance over the sidecar's own store.
pub(crate) struct InstanceSecrets {
    remote_id: String,
    engine: EngineSecrets,
    inner: Arc<dyn SecretStore>,
}

impl InstanceSecrets {
    pub(crate) fn new(remote_id: &str, engine: EngineSecrets, inner: Arc<dyn SecretStore>) -> Self {
        Self {
            remote_id: remote_id.to_owned(),
            engine,
            inner,
        }
    }
}

impl std::fmt::Debug for InstanceSecrets {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut names: Vec<&str> = self.engine.keys().copied().collect();
        names.sort_unstable();
        f.debug_struct("InstanceSecrets")
            .field("remote_id", &self.remote_id)
            .field("engine_held", &names)
            .finish()
    }
}

fn refused() -> StoreError {
    StoreError::bad_request("engine-held secrets are never written by the sidecar")
}

impl SecretStore for InstanceSecrets {
    fn get(&self, remote_id: &str, name: &str) -> Result<Option<String>> {
        if engine_held(name) {
            if remote_id != self.remote_id {
                return Ok(None);
            }
            return Ok(self.engine.get(name).map(|v| v.as_str().to_owned()));
        }
        self.inner.get(remote_id, name)
    }

    fn set(&self, remote_id: &str, name: &str, value: &str) -> Result<()> {
        if engine_held(name) {
            return Err(refused());
        }
        self.inner.set(remote_id, name, value)
    }

    fn delete(&self, remote_id: &str, name: &str) -> Result<()> {
        if engine_held(name) {
            return Err(refused());
        }
        self.inner.delete(remote_id, name)
    }
}

#[cfg(test)]
mod tests {
    use zeroize::Zeroizing;

    use super::*;
    use crate::secrets::{MemorySecretStore, KEY, REFRESH_TOKEN};

    #[test]
    fn engine_names_never_reach_the_inner_store() {
        let inner = Arc::new(MemorySecretStore::default());
        let mut engine = EngineSecrets::new();
        engine.insert(S3_SECRET_KEY, Zeroizing::new("s3-value".to_owned()));
        let s = InstanceSecrets::new("r1", engine, inner.clone());
        assert_eq!(
            s.get("r1", S3_SECRET_KEY).unwrap().as_deref(),
            Some("s3-value")
        );
        assert_eq!(s.get("r2", S3_SECRET_KEY).unwrap(), None);
        assert_eq!(s.get("r1", WEBDAV_PASSWORD).unwrap(), None);
        assert!(s.set("r1", S3_SECRET_KEY, "x").is_err());
        assert!(s.delete("r1", CLIENT_SECRET).is_err());
        assert!(inner.is_empty());
        s.set("r1", KEY, "k").unwrap();
        s.set("r1", REFRESH_TOKEN, "t").unwrap();
        assert!(inner.contains("r1/key") && inner.contains("r1/refresh-token"));
        assert_eq!(s.get("r1", KEY).unwrap().as_deref(), Some("k"));
        s.delete("r1", KEY).unwrap();
        assert!(!inner.contains("r1/key"));
        assert!(!format!("{s:?}").contains("s3-value"));
    }
}
