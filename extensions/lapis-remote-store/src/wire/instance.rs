//! What the sidecar holds between calls: host facts from `initialize` and `hostParamsChanged`,
//! one [`Instance`] per configured `remoteId`, and the running `authorize` flows.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use serde_json::Value;
use tokio::task::AbortHandle;

use super::error::{from_store, Ctx, RpcError};
use super::secrets::InstanceSecrets;
use super::LogFn;
use crate::config::RemoteConfig;
use crate::oauth::{HostOauthClient, HostOauthClients};
use crate::secrets::SecretStore;
use crate::{Limits, Store, StoreError};

/// Limits on the wire: a pushed batch of at most 6 MiB (pull pages stay under the 8 MiB line
/// limit) and at most 1000 hashes per `hasBlobs`.
pub(crate) const WIRE_LIMITS: Limits = Limits {
    max_blob_bytes: 256 * 1024 * 1024,
    max_batch_bytes: 6 * 1024 * 1024,
    max_pull_batches: 256,
    max_has_blobs: 1000,
};

/// Facts from `initialize` and `hostParamsChanged`. `initialize.remoteIds` is not kept: the
/// keychain cannot be listed, so other remotes' entries are never swept.
#[derive(Default)]
pub(crate) struct HostState {
    pub device_id: Option<String>,
    pub oauth_clients: HostOauthClients,
}

/// One configured remote. A store that failed to build keeps its error, which `status`
/// reports (configure itself succeeds without a token or key).
pub(crate) struct Instance {
    pub remote_id: String,
    pub cfg: RemoteConfig,
    /// The OAuth clients the store was built with (call params, else host params).
    pub clients: HostOauthClients,
    pub secrets: Arc<InstanceSecrets>,
    pub store: Result<Arc<Store>, StoreError>,
    /// Serializes the automatic set-up of an unencrypted remote.
    pub init_lock: tokio::sync::Mutex<()>,
}

impl Instance {
    pub(crate) fn build(
        cfg: RemoteConfig,
        clients: HostOauthClients,
        secrets: Arc<InstanceSecrets>,
    ) -> Self {
        let dyn_secrets: Arc<dyn SecretStore> = secrets.clone();
        let store = Store::from_config_with_clients(&cfg, dyn_secrets, &clients)
            .map(|s| Arc::new(s.with_limits(WIRE_LIMITS)));
        Self {
            remote_id: cfg.remote_id.clone(),
            cfg,
            clients,
            secrets,
            store,
            init_lock: tokio::sync::Mutex::new(()),
        }
    }

    /// The store, or its build error as a wire error.
    pub(crate) fn store(&self) -> Result<Arc<Store>, RpcError> {
        self.store.clone().map_err(|e| from_store(&e, Ctx::General))
    }
}

/// `oauthClients` from host params or call params. `None` when absent or not an object;
/// a malformed provider entry reads as absent. Log lines never hold values.
pub(crate) fn parse_oauth_clients(
    value: Option<&Value>,
    log: &LogFn,
    source: &str,
) -> Option<HostOauthClients> {
    let map = match value {
        None | Some(Value::Null) => return None,
        Some(Value::Object(map)) => map,
        Some(_) => {
            log(&format!("{source}: oauthClients is not an object; ignored"));
            return None;
        }
    };
    let entry = |key: &str| -> Option<HostOauthClient> {
        let v = map.get(key)?;
        match serde_json::from_value(v.clone()) {
            Ok(c) => Some(c),
            Err(_) => {
                log(&format!(
                    "{source}: the oauthClients entry for {key} is malformed; ignored"
                ));
                None
            }
        }
    };
    Some(HostOauthClients {
        gdrive: entry("gdrive"),
        onedrive: entry("onedrive"),
        dropbox: entry("dropbox"),
    })
}

/// Everything held between calls.
#[derive(Default)]
pub(crate) struct Registry {
    host: Mutex<HostState>,
    instances: Mutex<HashMap<String, Arc<Instance>>>,
    authorize: Mutex<HashMap<String, AbortHandle>>,
}

impl Registry {
    pub(crate) fn set_device_id(&self, device_id: Option<String>) {
        if let Ok(mut h) = self.host.lock() {
            h.device_id = device_id;
        }
    }

    /// Replaces the held host params (`initialize.hostParams`, `hostParamsChanged`).
    pub(crate) fn set_host_params(&self, host_params: &Value, log: &LogFn) {
        let clients = parse_oauth_clients(host_params.get("oauthClients"), log, "hostParams")
            .unwrap_or_default();
        if let Ok(mut h) = self.host.lock() {
            h.oauth_clients = clients;
        }
    }

    pub(crate) fn device_id(&self) -> Option<String> {
        self.host.lock().ok().and_then(|h| h.device_id.clone())
    }

    pub(crate) fn host_clients(&self) -> HostOauthClients {
        self.host
            .lock()
            .map(|h| h.oauth_clients.clone())
            .unwrap_or_default()
    }

    pub(crate) fn get(&self, remote_id: &str) -> Result<Arc<Instance>, RpcError> {
        self.instances
            .lock()
            .ok()
            .and_then(|m| m.get(remote_id).cloned())
            .ok_or_else(RpcError::unknown_instance)
    }

    pub(crate) fn insert(&self, instance: Instance) {
        if let Ok(mut m) = self.instances.lock() {
            m.insert(instance.remote_id.clone(), Arc::new(instance));
        }
    }

    /// Replaces an instance only if it is still the one `old` points at.
    pub(crate) fn replace(&self, old: &Arc<Instance>, new: Instance) -> bool {
        let Ok(mut m) = self.instances.lock() else {
            return false;
        };
        match m.get(&old.remote_id) {
            Some(current) if Arc::ptr_eq(current, old) => {
                m.insert(new.remote_id.clone(), Arc::new(new));
                true
            }
            _ => false,
        }
    }

    pub(crate) fn remove(&self, remote_id: &str) {
        if let Ok(mut m) = self.instances.lock() {
            m.remove(remote_id);
        }
    }

    /// Records a new `authorize` flow, aborting the one it replaces.
    pub(crate) fn set_authorize(&self, remote_id: &str, handle: AbortHandle) {
        if let Ok(mut m) = self.authorize.lock() {
            if let Some(old) = m.insert(remote_id.to_owned(), handle) {
                old.abort();
            }
        }
    }

    pub(crate) fn abort_authorize(&self, remote_id: &str) {
        if let Some(h) = self
            .authorize
            .lock()
            .ok()
            .and_then(|mut m| m.remove(remote_id))
        {
            h.abort();
        }
    }

    pub(crate) fn abort_all_authorize(&self) {
        if let Ok(mut m) = self.authorize.lock() {
            m.drain().for_each(|(_, h)| h.abort());
        }
    }
}
