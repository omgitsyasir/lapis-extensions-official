//! `status`: `{state, code?, action?, message?}` with the action the person should take.
//! `usedBytes`, `quotaBytes` and `detail` exist in the type but are never set in v1 (OpenDAL
//! 0.57 reports no usage).

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::error::{wire_code, Ctx};
use super::instance::Instance;
use super::setup::RemoteOnly;
use super::{params, Handled, Shared};
use crate::oauth::token::HttpPost;
use crate::oauth::Provider;
use crate::{ErrorCode, StoreError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WireState {
    Ok,
    Degraded,
    Offline,
    AuthRequired,
    Locked,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    Authorize,
    EditConfig,
    Unlock,
    Create,
}

/// The protocol's `Status` (also the body of `statusChanged`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireStatus {
    pub state: WireState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<Action>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quota_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<Value>,
}

impl WireStatus {
    pub fn ok() -> Self {
        Self {
            state: WireState::Ok,
            code: None,
            action: None,
            message: None,
            used_bytes: None,
            quota_bytes: None,
            detail: None,
        }
    }
}

/// The status a library error stands for on this instance.
pub(crate) fn from_error(err: &StoreError, drive: bool) -> WireStatus {
    let (state, action) = match err.code {
        ErrorCode::AuthRequired if drive => (WireState::AuthRequired, Some(Action::Authorize)),
        ErrorCode::AuthRequired => (WireState::AuthRequired, Some(Action::EditConfig)),
        ErrorCode::Locked => (WireState::Locked, Some(Action::Unlock)),
        ErrorCode::NotInitialized => (WireState::Locked, Some(Action::Create)),
        ErrorCode::SecretStoreUnavailable => (WireState::Error, None),
        ErrorCode::Offline => (WireState::Offline, None),
        ErrorCode::OauthClientMissing | ErrorCode::Config | ErrorCode::FormatMismatch => {
            (WireState::Error, Some(Action::EditConfig))
        }
        _ => (WireState::Error, None),
    };
    WireStatus {
        state,
        code: Some(wire_code(err.code, Ctx::General).to_owned()),
        action,
        message: Some(err.message.clone()),
        ..WireStatus::ok()
    }
}

fn code_of(text: &str) -> ErrorCode {
    ErrorCode::ALL
        .into_iter()
        .find(|c| c.as_str() == text)
        .unwrap_or(ErrorCode::Backend)
}

async fn status_of<H: HttpPost>(sh: &Shared<H>, inst: &Instance) -> WireStatus {
    let drive = Provider::for_backend(&inst.cfg.backend).is_some();
    let store = match &inst.store {
        Err(e) => return from_error(e, drive),
        Ok(store) => store,
    };
    let read = |s: crate::Status| match s.code {
        None => Ok(()),
        Some(code) => Err(StoreError::new(
            code_of(code),
            s.message.unwrap_or_default(),
        )),
    };
    let mut result = read(store.status().await);
    let empty = matches!(&result, Err(e) if e.code == ErrorCode::NotInitialized);
    if empty && !store.mode().is_encrypted() {
        // An unencrypted remote needs no passphrase: the first status sets it up.
        let _guard = inst.init_lock.lock().await;
        let done = match store.is_initialized().await {
            Ok(true) => Ok(()),
            Ok(false) => store.init(None, sh.deps.kdf).await,
            Err(e) => Err(e),
        };
        result = match done {
            Ok(()) => read(store.status().await),
            Err(e) => Err(e),
        };
    }
    match result {
        Ok(()) => WireStatus::ok(),
        Err(e) => from_error(&e, drive),
    }
}

/// Never fails for a known instance.
pub(crate) async fn status<H: HttpPost>(sh: &Arc<Shared<H>>, p: &str) -> Handled {
    let p: RemoteOnly = params(p)?;
    let inst = sh.reg.get(&p.remote_id)?;
    let st = status_of(sh, &inst).await;
    let value = serde_json::to_value(&st).unwrap_or_default();
    Ok(value.into())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn actions_per_error() {
        let s = |e: StoreError, drive: bool| serde_json::to_value(from_error(&e, drive)).unwrap();
        let auth = s(StoreError::auth_required("sign in"), true);
        assert_eq!(
            auth,
            json!({"state": "authRequired", "code": "remote.auth-required",
                "action": "authorize", "message": "sign in"})
        );
        assert_eq!(
            s(StoreError::auth_required("x"), false)["action"],
            "editConfig"
        );
        assert_eq!(s(StoreError::locked("x"), false)["action"], "unlock");
        let empty = s(StoreError::not_initialized("x"), false);
        assert_eq!(
            (&empty["state"], &empty["action"]),
            (&json!("locked"), &json!("create"))
        );
        let kc = s(StoreError::secret_store_unavailable("x"), false);
        assert_eq!(kc["state"], "error");
        assert_eq!(kc["code"], "remote.secret-store-unavailable");
        assert!(kc.get("action").is_none());
        let oc = s(StoreError::oauth_client_missing("x"), true);
        assert_eq!(
            (&oc["code"], &oc["action"]),
            (&json!("remote.oauth-client-missing"), &json!("editConfig"))
        );
        assert_eq!(s(StoreError::offline("x"), true)["state"], "offline");
        assert_eq!(
            serde_json::to_value(WireStatus::ok()).unwrap(),
            json!({"state": "ok"})
        );
    }
}
