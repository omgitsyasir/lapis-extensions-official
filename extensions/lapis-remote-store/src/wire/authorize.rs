//! `authorize`: binds the loopback listener, answers the browser URL, and finishes the flow
//! in a background task that ends with the `authorized` notification.

use std::sync::Arc;

use serde::Deserialize;
use serde_json::{json, Value};
use zeroize::Zeroizing;

use super::error::{from_store, Ctx, RpcError};
use super::instance::{parse_oauth_clients, Instance};
use super::{params, send_authorized, Handled, Shared};
use crate::oauth::token::{exchange_code, HttpPost};
use crate::oauth::{
    authorization_request_for, loopback, resolve_client, save_tokens, HostOauthClients, Provider,
};
use crate::secrets::{SecretStore, CLIENT_SECRET};
use crate::{Result, StoreError};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AuthorizeParams {
    remote_id: String,
    #[serde(default)]
    oauth_clients: Option<Value>,
}

/// Starts the flow; a second `authorize` for the same remote replaces the first.
pub(crate) async fn authorize<H: HttpPost + 'static>(sh: &Arc<Shared<H>>, p: &str) -> Handled {
    let p: AuthorizeParams = params(p)?;
    let inst = sh.reg.get(&p.remote_id)?;
    let Some(provider) = Provider::for_backend(&inst.cfg.backend) else {
        return Err(RpcError::bad_request("this storage has no sign-in"));
    };
    let map = |e: StoreError| from_store(&e, Ctx::General);
    let clients = parse_oauth_clients(p.oauth_clients.as_ref(), &sh.deps.log, "authorize")
        .unwrap_or_else(|| inst.clients.clone());
    let user_secret = Zeroizing::new(
        inst.secrets
            .get(&inst.remote_id, CLIENT_SECRET)
            .map_err(map)?
            .unwrap_or_default(),
    );
    let client = resolve_client(&inst.cfg.backend, Some(&user_secret), &clients)
        .map_err(map)?
        .ok_or_else(|| RpcError::bad_request("this storage has no sign-in"))?;
    sh.reg.abort_authorize(&inst.remote_id);
    tokio::task::yield_now().await;
    let listener = loopback::bind(provider, None).await.map_err(map)?;
    let request = authorization_request_for(&client, listener.redirect_uri()).map_err(map)?;
    let auth_url = request.url.to_string();
    let (sh2, inst2) = (sh.clone(), inst.clone());
    let task = tokio::spawn(async move {
        let flow = async {
            let code = Zeroizing::new(
                listener
                    .wait_for_code(&request.state, sh2.deps.authorize_timeout)
                    .await?,
            );
            let tokens = exchange_code(
                sh2.deps.http.as_ref(),
                client.provider,
                &client.client_id,
                client.client_secret.as_deref(),
                &code,
                &request.verifier,
                &request.redirect_uri,
            )
            .await?;
            save_tokens(inst2.secrets.as_ref(), &inst2.remote_id, &tokens, &client)?;
            Ok(())
        };
        let result: Result<()> = flow.await;
        finish(&sh2, &inst2, clients, result);
    });
    sh.reg.set_authorize(&inst.remote_id, task.abort_handle());
    Ok(json!({ "authUrl": auth_url }).into())
}

/// Rebuilds the instance current for the remote (a configure may have replaced it during the
/// flow) with its new token and tells the engine.
fn finish<H: HttpPost>(
    sh: &Shared<H>,
    inst: &Arc<Instance>,
    clients: HostOauthClients,
    result: Result<()>,
) {
    match result {
        Ok(()) => {
            if let Ok(current) = sh.reg.get(&inst.remote_id) {
                let clients_for = if Arc::ptr_eq(&current, inst) {
                    clients
                } else {
                    current.clients.clone()
                };
                let rebuilt =
                    Instance::build(current.cfg.clone(), clients_for, current.secrets.clone());
                sh.reg.replace(&current, rebuilt);
            }
            send_authorized(&sh.out, &inst.remote_id, true, None);
        }
        Err(e) => send_authorized(&sh.out, &inst.remote_id, false, Some(&e.message)),
    }
}
