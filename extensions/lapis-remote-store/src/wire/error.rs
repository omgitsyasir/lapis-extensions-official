//! Wire errors: JSON-RPC `-32000` with `data.code` (a `remote.*` code) and `data.retryable`,
//! and `-32601` for a method this sidecar does not have. Library `store.*` codes are mapped
//! here. Keep every other dotted string out of this file: `just docs-check` reads its string
//! literals as the extension's wire error codes.

use serde_json::{json, Value};

use super::{METHOD_NOT_FOUND, SERVER_ERROR};
use crate::{ErrorCode, StoreError};

/// Where a library error is reported; only `getBlob` names a missing object differently.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ctx {
    General,
    GetBlob,
}

/// A JSON-RPC error object.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RpcError {
    pub code: i64,
    pub message: String,
    /// `data.code`; `None` for `-32601`.
    pub data_code: Option<&'static str>,
    pub paths: Option<Vec<String>>,
}

impl RpcError {
    pub(crate) fn remote(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code: SERVER_ERROR,
            message: message.into(),
            data_code: Some(code),
            paths: None,
        }
    }

    pub(crate) fn method_not_found() -> Self {
        Self {
            code: METHOD_NOT_FOUND,
            message: "method not found".to_owned(),
            data_code: None,
            paths: None,
        }
    }

    pub(crate) fn invalid_config(message: impl Into<String>, paths: Vec<String>) -> Self {
        Self {
            paths: Some(paths),
            ..Self::remote("remote.invalid-config", message)
        }
    }

    pub(crate) fn unknown_instance() -> Self {
        Self::remote(
            "remote.unknown-instance",
            "this remote is not configured here",
        )
    }

    pub(crate) fn already_initialized() -> Self {
        Self::remote(
            "remote.already-initialized",
            "encryption is already set up on this remote",
        )
    }

    pub(crate) fn cursor_expired() -> Self {
        Self::remote("remote.cursor-expired", "the cursor is not valid here")
    }

    pub(crate) fn bad_request(message: impl Into<String>) -> Self {
        Self::remote("remote.bad-request", message)
    }

    pub(crate) fn failed(message: impl Into<String>) -> Self {
        Self::remote("remote.failed", message)
    }

    /// Whether the engine may retry the same call later on its own.
    pub(crate) fn retryable(&self) -> bool {
        self.data_code == Some("remote.offline")
    }

    pub(crate) fn to_json(&self) -> Value {
        let Some(code) = self.data_code else {
            return json!({"code": self.code, "message": self.message});
        };
        let mut data = json!({"code": code, "retryable": self.retryable()});
        if let Some(paths) = &self.paths {
            data["paths"] = json!(paths);
        }
        json!({"code": self.code, "message": self.message, "data": data})
    }
}

/// The wire code of a library code.
pub(crate) fn wire_code(code: ErrorCode, ctx: Ctx) -> &'static str {
    match code {
        ErrorCode::AuthRequired => "remote.auth-required",
        ErrorCode::Locked => "remote.locked",
        ErrorCode::NotInitialized => "remote.not-initialized",
        ErrorCode::SecretStoreUnavailable => "remote.secret-store-unavailable",
        ErrorCode::WrongPassphrase => "remote.wrong-passphrase",
        ErrorCode::Offline => "remote.offline",
        ErrorCode::NotFound if ctx == Ctx::GetBlob => "remote.blob-not-found",
        ErrorCode::NotFound => "remote.not-found",
        ErrorCode::Integrity => "remote.integrity",
        ErrorCode::TooLarge => "remote.too-large",
        ErrorCode::Config => "remote.invalid-config",
        ErrorCode::FormatMismatch => "remote.format-mismatch",
        ErrorCode::BadRequest => "remote.bad-request",
        ErrorCode::Oauth => "remote.oauth",
        ErrorCode::OauthClientMissing => "remote.oauth-client-missing",
        ErrorCode::Io => "remote.io",
        ErrorCode::Backend => "remote.failed",
    }
}

/// A library error as a wire error; the message is the library's (never a secret).
pub(crate) fn from_store(err: &StoreError, ctx: Ctx) -> RpcError {
    let mut out = RpcError::remote(wire_code(err.code, ctx), err.message.clone());
    if err.code == ErrorCode::Config {
        out.paths = Some(Vec::new());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn protocol_shaped(code: &str) -> bool {
        let b = code.as_bytes();
        (1..=64).contains(&b.len())
            && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit())
            && b.iter().all(|c| {
                c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'.' | b'_' | b'-')
            })
    }

    #[test]
    fn every_store_code_maps_to_a_remote_code() {
        for code in ErrorCode::ALL {
            for ctx in [Ctx::General, Ctx::GetBlob] {
                let wire = wire_code(code, ctx);
                assert!(
                    protocol_shaped(wire) && wire.starts_with("remote."),
                    "{wire}"
                );
            }
        }
    }

    #[test]
    fn the_mapping_table_is_pinned() {
        let table: Vec<(&str, &str)> = ErrorCode::ALL
            .iter()
            .map(|c| (c.as_str(), wire_code(*c, Ctx::General)))
            .collect();
        let pinned = [
            "auth-required",
            "locked",
            "not-initialized",
            "secret-store-unavailable",
            "wrong-passphrase",
            "offline",
            "not-found",
            "integrity",
            "too-large",
            "invalid-config",
            "format-mismatch",
            "bad-request",
            "oauth",
            "oauth-client-missing",
            "io",
            "failed",
        ];
        for ((_, wire), want) in table.iter().zip(pinned) {
            assert_eq!(wire.strip_prefix("remote."), Some(want));
        }
        assert_eq!(
            wire_code(ErrorCode::NotFound, Ctx::GetBlob),
            "remote.blob-not-found"
        );
    }

    #[test]
    fn json_shapes() {
        let off = from_store(&StoreError::offline("down"), Ctx::General).to_json();
        assert_eq!(
            off,
            json!({"code": -32000, "message": "down",
                "data": {"code": "remote.offline", "retryable": true}})
        );
        let cfg = from_store(&StoreError::config("bad"), Ctx::General).to_json();
        assert_eq!(cfg["data"]["paths"], json!([]));
        assert_eq!(cfg["data"]["retryable"], false);
        assert_eq!(
            RpcError::method_not_found().to_json(),
            json!({"code": -32601, "message": "method not found"})
        );
    }
}
