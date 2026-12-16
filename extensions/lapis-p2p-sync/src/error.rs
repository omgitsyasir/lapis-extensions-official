//! Wire errors: JSON-RPC `-32000` with `data {code, retryable, paths?}` (a `remote.*` code),
//! `-32601` for a method this sidecar does not have and `-32602` for params it cannot decode.
//! The device-group library's failures are mapped here. Keep every other dotted string out of
//! this file: `just docs-check` reads its string literals as the extension's error codes.

use lapis_p2p::group::{GroupErrorCode, RemoteFailure};
use serde_json::{json, Value};

use crate::wire::{INVALID_PARAMS, METHOD_NOT_FOUND, SERVER_ERROR};

pub(crate) const UNKNOWN_INSTANCE: &str = "remote.unknown-instance";
pub(crate) const OFFLINE: &str = "remote.offline";
pub(crate) const CURSOR_EXPIRED: &str = "remote.cursor-expired";
pub(crate) const BLOB_UNAVAILABLE: &str = "remote.blob-unavailable";
pub(crate) const BLOB_NOT_FOUND: &str = "remote.blob-not-found";
pub(crate) const TOO_LARGE: &str = "remote.too-large";
pub(crate) const BAD_REQUEST: &str = "remote.bad-request";
pub(crate) const INTEGRITY: &str = "remote.integrity";
pub(crate) const IO: &str = "remote.io";
pub(crate) const FAILED: &str = "remote.failed";
pub(crate) const DAEMON_NOT_CONFIGURED: &str = "remote.daemon-not-configured";

/// Every code this sidecar sends, in documentation order.
pub const CODES: [&str; 11] = [
    UNKNOWN_INSTANCE,
    OFFLINE,
    CURSOR_EXPIRED,
    BLOB_UNAVAILABLE,
    BLOB_NOT_FOUND,
    TOO_LARGE,
    BAD_REQUEST,
    INTEGRITY,
    IO,
    FAILED,
    DAEMON_NOT_CONFIGURED,
];

/// A JSON-RPC error object.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{code}: {message}")]
pub struct RpcError {
    pub code: i64,
    pub message: String,
    /// `data.code`; `None` for `-32601` and `-32602`.
    pub data_code: Option<&'static str>,
    /// `data.paths`; this sidecar never sends it (no instance config to refuse), but a
    /// scripted backend in the tests may.
    pub paths: Option<Vec<String>>,
}

impl RpcError {
    /// A `-32000` error with `data.code`.
    pub fn remote(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code: SERVER_ERROR,
            message: message.into(),
            data_code: Some(code),
            paths: None,
        }
    }

    pub fn method_not_found() -> Self {
        Self {
            code: METHOD_NOT_FOUND,
            message: "method not found".to_owned(),
            data_code: None,
            paths: None,
        }
    }

    pub fn invalid_params(message: impl Into<String>) -> Self {
        Self {
            code: INVALID_PARAMS,
            message: message.into(),
            data_code: None,
            paths: None,
        }
    }

    pub fn unknown_instance() -> Self {
        Self::remote(UNKNOWN_INSTANCE, "this remote is not configured here")
    }

    pub fn cursor_expired() -> Self {
        Self::remote(CURSOR_EXPIRED, "the cursor is not valid here")
    }

    pub fn blob_not_found(message: impl Into<String>) -> Self {
        Self::remote(BLOB_NOT_FOUND, message)
    }

    pub fn bad_request(message: impl Into<String>) -> Self {
        Self::remote(BAD_REQUEST, message)
    }

    pub fn failed(message: impl Into<String>) -> Self {
        Self::remote(FAILED, message)
    }

    /// The `remote.*` code, when this is a server error.
    pub fn remote_code(&self) -> Option<&'static str> {
        self.data_code
    }

    /// Whether the engine may retry the same call later on its own.
    pub fn retryable(&self) -> bool {
        matches!(self.data_code, Some(OFFLINE | BLOB_UNAVAILABLE))
    }

    pub fn to_json(&self) -> Value {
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
fn group_code(code: GroupErrorCode) -> &'static str {
    match code {
        GroupErrorCode::DaemonUnavailable => OFFLINE,
        GroupErrorCode::PeerOffline | GroupErrorCode::Pending => BLOB_UNAVAILABLE,
        GroupErrorCode::NotFound => BLOB_NOT_FOUND,
        GroupErrorCode::TooLarge => TOO_LARGE,
        GroupErrorCode::BadRequest => BAD_REQUEST,
        GroupErrorCode::Integrity => INTEGRITY,
        GroupErrorCode::Io => IO,
        GroupErrorCode::DaemonError | GroupErrorCode::Config => FAILED,
    }
}

/// A failure of the device group as a wire error; the message is the library's.
pub fn from_failure(failure: &RemoteFailure) -> RpcError {
    match failure {
        RemoteFailure::UnknownInstance => RpcError::unknown_instance(),
        RemoteFailure::NotConfigured(m) => RpcError::remote(DAEMON_NOT_CONFIGURED, m.clone()),
        RemoteFailure::CursorExpired => RpcError::cursor_expired(),
        RemoteFailure::BlobUnavailable(m) => RpcError::remote(BLOB_UNAVAILABLE, m.clone()),
        RemoteFailure::BlobNotFound(m) => RpcError::blob_not_found(m.clone()),
        RemoteFailure::Group(e) => RpcError::remote(group_code(e.code), e.message.clone()),
    }
}

#[cfg(test)]
mod tests {
    use lapis_p2p::group::GroupError;

    use super::*;

    fn shaped(code: &str) -> bool {
        let b = code.as_bytes();
        (1..=64).contains(&b.len())
            && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit())
            && b.iter().all(|c| {
                c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'.' | b'_' | b'-')
            })
    }

    #[test]
    fn codes_are_protocol_shaped_and_unique() {
        let mut seen = std::collections::HashSet::new();
        for code in CODES {
            assert!(shaped(code) && code.starts_with("remote."), "{code}");
            assert!(seen.insert(code), "{code}");
        }
    }

    #[test]
    fn the_mapping_table_is_pinned() {
        let table = [
            (GroupErrorCode::BadRequest, BAD_REQUEST),
            (GroupErrorCode::DaemonUnavailable, OFFLINE),
            (GroupErrorCode::DaemonError, FAILED),
            (GroupErrorCode::PeerOffline, BLOB_UNAVAILABLE),
            (GroupErrorCode::Pending, BLOB_UNAVAILABLE),
            (GroupErrorCode::NotFound, BLOB_NOT_FOUND),
            (GroupErrorCode::Integrity, INTEGRITY),
            (GroupErrorCode::TooLarge, TOO_LARGE),
            (GroupErrorCode::Config, FAILED),
            (GroupErrorCode::Io, IO),
        ];
        assert_eq!(table.len(), GroupErrorCode::ALL.len());
        for (group, wire) in table {
            let e = from_failure(&RemoteFailure::Group(GroupError::new(group, "m")));
            assert_eq!(e.remote_code(), Some(wire), "{group:?}");
            assert_eq!(e.message, "m");
        }
        let cases = [
            (RemoteFailure::UnknownInstance, UNKNOWN_INSTANCE),
            (
                RemoteFailure::NotConfigured("x".into()),
                DAEMON_NOT_CONFIGURED,
            ),
            (RemoteFailure::CursorExpired, CURSOR_EXPIRED),
            (RemoteFailure::BlobUnavailable("x".into()), BLOB_UNAVAILABLE),
            (RemoteFailure::BlobNotFound("x".into()), BLOB_NOT_FOUND),
        ];
        for (failure, wire) in cases {
            assert_eq!(from_failure(&failure).remote_code(), Some(wire));
        }
    }

    #[test]
    fn only_offline_and_blob_unavailable_are_retryable_and_paths_only_when_set() {
        for code in CODES {
            let e = RpcError::remote(code, "m");
            assert_eq!(e.retryable(), code == OFFLINE || code == BLOB_UNAVAILABLE);
            assert!(e.to_json()["data"].get("paths").is_none());
        }
        let e = RpcError {
            paths: Some(vec!["/x".to_owned()]),
            ..RpcError::bad_request("m")
        };
        assert_eq!(
            e.to_json(),
            json!({"code": -32000, "message": "m",
                "data": {"code": BAD_REQUEST, "retryable": false, "paths": ["/x"]}})
        );
        assert_eq!(
            RpcError::method_not_found().to_json(),
            json!({"code": -32601, "message": "method not found"})
        );
        assert_eq!(RpcError::invalid_params("x").to_json()["code"], -32602);
    }
}
