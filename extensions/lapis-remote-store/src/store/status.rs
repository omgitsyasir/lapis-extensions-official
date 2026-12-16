//! `status`: a summary that never fails.

use serde::Serialize;

use super::Store;
use crate::{ErrorCode, StoreError};

/// Serializes as `ok`, `offline`, `authRequired`, `locked` or `error`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum StatusState {
    Ok,
    Offline,
    AuthRequired,
    Locked,
    Error,
}

/// Remote health. `used_bytes` and `quota_bytes` are always `None` in v1 (OpenDAL 0.57
/// exposes no quota).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub state: StatusState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub used_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quota_bytes: Option<u64>,
}

impl Store {
    /// Reads `format.json` (and the stored key) and reports the state.
    pub async fn status(&self) -> Status {
        match self.session().await {
            Ok(_) => Status {
                state: StatusState::Ok,
                message: None,
                code: None,
                used_bytes: None,
                quota_bytes: None,
            },
            Err(err) => status_from_error(err),
        }
    }
}

/// The status an error stands for: `offline`, `authRequired` and `locked` for their codes;
/// `error` for everything else, including `store.not-initialized` (an empty remote: the caller
/// decides whether that means "create") and `store.secret-store-unavailable` (the keychain is
/// not reachable, which is not the same as locked).
pub fn status_from_error(err: StoreError) -> Status {
    let state = match err.code {
        ErrorCode::Offline => StatusState::Offline,
        ErrorCode::AuthRequired => StatusState::AuthRequired,
        ErrorCode::Locked => StatusState::Locked,
        ErrorCode::NotInitialized | ErrorCode::SecretStoreUnavailable => StatusState::Error,
        _ => StatusState::Error,
    };
    Status {
        state,
        message: Some(err.message),
        code: Some(err.code.as_str()),
        used_bytes: None,
        quota_bytes: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_states() {
        let state = |e: StoreError| status_from_error(e).state;
        assert_eq!(state(StoreError::offline("x")), StatusState::Offline);
        assert_eq!(
            state(StoreError::auth_required("x")),
            StatusState::AuthRequired
        );
        assert_eq!(state(StoreError::locked("x")), StatusState::Locked);
        assert_eq!(state(StoreError::not_initialized("x")), StatusState::Error);
        let s = status_from_error(StoreError::secret_store_unavailable("x"));
        assert_eq!(s.state, StatusState::Error);
        assert_eq!(s.code, Some("store.secret-store-unavailable"));
    }
}
