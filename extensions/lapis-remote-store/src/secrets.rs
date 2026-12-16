//! Secret storage: the OS keychain in production, memory in tests. Values are never
//! logged or displayed.

use std::collections::HashMap;
use std::sync::Mutex;

use crate::config::validate_remote_id;
use crate::{Result, StoreError};

/// Keychain service name.
pub const SERVICE: &str = "lapis-remote-store";
/// The derived master key (base64), present while the remote is unlocked.
pub const KEY: &str = "key";
pub const REFRESH_TOKEN: &str = "refresh-token";
pub const CLIENT_SECRET: &str = "client-secret";
/// The OAuth client id the stored refresh token was issued to. Not secret; kept next to the
/// token so a changed client is detected.
pub const OAUTH_CLIENT_ID: &str = "oauth-client-id";
pub const S3_SECRET_KEY: &str = "s3-secret-key";
pub const WEBDAV_PASSWORD: &str = "webdav-password";

/// Every name this extension has stored for a remote, current and legacy; [`forget_remote`]
/// deletes them all.
pub const NAMES: [&str; 6] = [
    KEY,
    REFRESH_TOKEN,
    CLIENT_SECRET,
    OAUTH_CLIENT_ID,
    S3_SECRET_KEY,
    WEBDAV_PASSWORD,
];

/// Deletes every secret of `remote_id` listed in [`NAMES`]; missing entries are fine.
pub fn forget_remote(store: &dyn SecretStore, remote_id: &str) -> Result<()> {
    for name in NAMES {
        store.delete(remote_id, name)?;
    }
    Ok(())
}

/// Per-remote named secrets.
pub trait SecretStore: Send + Sync {
    fn get(&self, remote_id: &str, name: &str) -> Result<Option<String>>;
    fn set(&self, remote_id: &str, name: &str, value: &str) -> Result<()>;
    /// Deleting a missing entry is not an error.
    fn delete(&self, remote_id: &str, name: &str) -> Result<()>;
}

/// The keychain account of one secret: `<remoteId>/<name>`.
pub fn account(remote_id: &str, name: &str) -> Result<String> {
    validate_remote_id(remote_id)?;
    Ok(format!("{remote_id}/{name}"))
}

/// The OS keychain: Windows Credential Manager, macOS Keychain, or the Linux Secret
/// Service (GNOME Keyring, KWallet).
#[derive(Debug, Default, Clone, Copy)]
pub struct KeychainSecretStore;

fn keychain_error(err: keyring::Error) -> StoreError {
    match err {
        keyring::Error::NoStorageAccess(_) | keyring::Error::PlatformFailure(_) => {
            StoreError::secret_store_unavailable("the OS keychain is not available")
        }
        // Fixed messages: never format the keyring error itself.
        keyring::Error::BadEncoding(_) => StoreError::backend("keychain entry is not UTF-8"),
        keyring::Error::Ambiguous(_) => StoreError::backend("keychain entry is ambiguous"),
        _ => StoreError::backend("keychain request was rejected"),
    }
}

impl KeychainSecretStore {
    fn entry(remote_id: &str, name: &str) -> Result<keyring::Entry> {
        keyring::Entry::new(SERVICE, &account(remote_id, name)?).map_err(keychain_error)
    }
}

impl SecretStore for KeychainSecretStore {
    fn get(&self, remote_id: &str, name: &str) -> Result<Option<String>> {
        match Self::entry(remote_id, name)?.get_password() {
            Ok(value) => Ok(Some(value)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(err) => Err(keychain_error(err)),
        }
    }

    fn set(&self, remote_id: &str, name: &str, value: &str) -> Result<()> {
        Self::entry(remote_id, name)?
            .set_password(value)
            .map_err(keychain_error)
    }

    fn delete(&self, remote_id: &str, name: &str) -> Result<()> {
        match Self::entry(remote_id, name)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(err) => Err(keychain_error(err)),
        }
    }
}

/// In-memory secrets, for tests and development.
#[derive(Default)]
pub struct MemorySecretStore(Mutex<HashMap<String, String>>);

impl std::fmt::Debug for MemorySecretStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "MemorySecretStore(<{} entries>)", self.len())
    }
}

impl MemorySecretStore {
    fn map(&self) -> Result<std::sync::MutexGuard<'_, HashMap<String, String>>> {
        self.0
            .lock()
            .map_err(|_| StoreError::io("secret store lock is poisoned"))
    }

    /// Number of stored secrets.
    pub fn len(&self) -> usize {
        self.map().map(|m| m.len()).unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Whether an entry exists under `<remoteId>/<name>`.
    pub fn contains(&self, account: &str) -> bool {
        self.map().is_ok_and(|m| m.contains_key(account))
    }
}

impl SecretStore for MemorySecretStore {
    fn get(&self, remote_id: &str, name: &str) -> Result<Option<String>> {
        let key = account(remote_id, name)?;
        Ok(self.map()?.get(&key).cloned())
    }

    fn set(&self, remote_id: &str, name: &str, value: &str) -> Result<()> {
        let key = account(remote_id, name)?;
        self.map()?.insert(key, value.to_owned());
        Ok(())
    }

    fn delete(&self, remote_id: &str, name: &str) -> Result<()> {
        let key = account(remote_id, name)?;
        self.map()?.remove(&key);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_set_get_delete() {
        let s = MemorySecretStore::default();
        assert_eq!(s.get("r1", KEY).unwrap(), None);
        s.set("r1", KEY, "v").unwrap();
        assert_eq!(s.get("r1", KEY).unwrap().as_deref(), Some("v"));
        assert!(s.contains("r1/key"));
        assert_eq!(s.len(), 1);
        s.delete("r1", KEY).unwrap();
        s.delete("r1", KEY).unwrap();
        assert!(s.is_empty());
        assert!(!format!("{s:?}").contains('v'));
    }

    #[test]
    fn forget_remote_deletes_every_name_of_that_remote_only() {
        let s = MemorySecretStore::default();
        for name in NAMES {
            s.set("r1", name, "v").unwrap();
        }
        s.set("r2", KEY, "v").unwrap();
        forget_remote(&s, "r1").unwrap();
        forget_remote(&s, "r1").unwrap();
        assert_eq!(s.len(), 1);
        assert!(s.contains("r2/key"));
    }

    #[test]
    fn account_format() {
        assert_eq!(
            account("remote-1", REFRESH_TOKEN).unwrap(),
            "remote-1/refresh-token"
        );
        assert!(account("../x", KEY).is_err());
    }
}
