//! `status`: a summary that never fails.

use serde::Serialize;

use super::Store;
use crate::ErrorCode;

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
        let err = match self.session().await {
            Ok(_) => {
                return Status {
                    state: StatusState::Ok,
                    message: None,
                    code: None,
                    used_bytes: None,
                    quota_bytes: None,
                }
            }
            Err(err) => err,
        };
        let state = match err.code {
            ErrorCode::Offline => StatusState::Offline,
            ErrorCode::AuthRequired => StatusState::AuthRequired,
            ErrorCode::Locked => StatusState::Locked,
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
}
