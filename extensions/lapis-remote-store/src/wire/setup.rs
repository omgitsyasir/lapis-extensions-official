//! `initialize`, `configure`, `forget`, `test`, `unlock` and `lock`.

use std::sync::Arc;

use serde::Deserialize;
use serde_json::{json, Value};
use zeroize::Zeroizing;

use super::config::{parse_config, parse_secrets};
use super::error::{from_store, Ctx, RpcError};
use super::instance::{parse_oauth_clients, Instance};
use super::secrets::InstanceSecrets;
use super::{params, Handled, Shared};
use crate::config::{validate_id, validate_remote_id};
use crate::oauth::token::HttpPost;
use crate::secrets::{forget_remote, SecretStore, KEY};
use crate::StoreError;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RemoteOnly {
    pub remote_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct InitializeParams {
    #[serde(default)]
    device_id: Option<String>,
    #[serde(default)]
    host_params: Value,
}

/// Always answers protocol version 1 (unknown params are ignored).
pub(crate) fn initialize<H: HttpPost>(sh: &Arc<Shared<H>>, p: &str) -> Handled {
    let p: InitializeParams = params(p)?;
    if let Some(id) = &p.device_id {
        validate_id("device", id).map_err(|e| from_store(&e, Ctx::General))?;
    }
    sh.reg.set_device_id(p.device_id);
    sh.reg.set_host_params(&p.host_params, &sh.deps.log);
    Ok(json!({"protocolVersion": 1}).into())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ConfigureParams {
    remote_id: String,
    #[serde(default)]
    config: Value,
    #[serde(default)]
    secrets: Option<Value>,
    #[serde(default)]
    oauth_clients: Option<Value>,
}

/// Validates the flat config and (re)builds the instance. A store that cannot be built yet
/// (no refresh token, no secret, no OAuth client) is kept as an error for `status`.
pub(crate) fn configure<H: HttpPost>(sh: &Arc<Shared<H>>, p: &str) -> Handled {
    let p: ConfigureParams = params(p)?;
    validate_remote_id(&p.remote_id).map_err(|e| from_store(&e, Ctx::General))?;
    let cfg = parse_config(&p.remote_id, &p.config)
        .map_err(|invalid| RpcError::invalid_config(invalid.message, invalid.paths))?;
    let clients = parse_oauth_clients(p.oauth_clients.as_ref(), &sh.deps.log, "configure")
        .unwrap_or_else(|| sh.reg.host_clients());
    let secrets = Arc::new(InstanceSecrets::new(
        &p.remote_id,
        parse_secrets(p.secrets.as_ref()),
        sh.deps.secrets.clone(),
    ));
    sh.reg.insert(Instance::build(cfg, clients, secrets));
    Ok(json!({}).into())
}

/// Drops the instance and deletes the sidecar's own secrets of it; unknown ids are fine.
pub(crate) fn forget<H: HttpPost>(sh: &Arc<Shared<H>>, p: &str) -> Handled {
    let p: RemoteOnly = params(p)?;
    sh.reg.abort_authorize(&p.remote_id);
    sh.reg.remove(&p.remote_id);
    forget_remote(sh.deps.secrets.as_ref(), &p.remote_id)
        .map_err(|e| from_store(&e, Ctx::General))?;
    Ok(json!({}).into())
}

/// Reachability and credentials; a failure is `{ok: false, message}`, never an error.
pub(crate) async fn test<H: HttpPost>(sh: &Arc<Shared<H>>, p: &str) -> Handled {
    let p: RemoteOnly = params(p)?;
    let inst = sh.reg.get(&p.remote_id)?;
    let outcome = match &inst.store {
        Err(e) => Err(e.clone()),
        Ok(store) => store.probe().await,
    };
    Ok(match outcome {
        Ok(()) => json!({"ok": true}),
        Err(e) => json!({"ok": false, "message": e.message}),
    }
    .into())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UnlockParams {
    remote_id: String,
    #[serde(default)]
    passphrase: Option<String>,
    #[serde(default)]
    create: bool,
}

fn not_initialized() -> RpcError {
    from_store(
        &StoreError::not_initialized("nothing is set up here yet"),
        Ctx::General,
    )
}

/// `create: true` sets up encryption on an empty remote; `create: false` opens it. An
/// unencrypted remote ignores the passphrase.
pub(crate) async fn unlock<H: HttpPost>(sh: &Arc<Shared<H>>, p: &str) -> Handled {
    let p: UnlockParams = params(p)?;
    let passphrase = Zeroizing::new(p.passphrase.unwrap_or_default());
    let inst = sh.reg.get(&p.remote_id)?;
    let store = inst.store()?;
    let map = |e: StoreError| from_store(&e, Ctx::General);
    let _guard = inst.init_lock.lock().await;
    let initialized = store.is_initialized().await.map_err(map)?;
    let encrypted = store.mode().is_encrypted();
    match (p.create, initialized) {
        (true, true) => return Err(RpcError::already_initialized()),
        (false, false) => return Err(not_initialized()),
        (true, false) if encrypted => {
            if passphrase.is_empty() {
                return Err(RpcError::bad_request("a passphrase is required"));
            }
            store
                .init(Some(&passphrase), sh.deps.kdf)
                .await
                .map_err(map)?;
        }
        (true, false) => store.init(None, sh.deps.kdf).await.map_err(map)?,
        (false, true) if encrypted => store.unlock(&passphrase).await.map_err(map)?,
        (false, true) => {}
    }
    Ok(json!({}).into())
}

/// Forgets the derived key; the instance stays.
pub(crate) fn lock<H: HttpPost>(sh: &Arc<Shared<H>>, p: &str) -> Handled {
    let p: RemoteOnly = params(p)?;
    let inst = sh.reg.get(&p.remote_id)?;
    let result = match &inst.store {
        Ok(store) => store.lock(),
        Err(_) => inst.secrets.delete(&inst.remote_id, KEY),
    };
    result.map_err(|e| from_store(&e, Ctx::General))?;
    Ok(json!({}).into())
}
