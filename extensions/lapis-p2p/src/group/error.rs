//! `group.*` error codes and the error type of the device-group library.
//!
//! Codes match the sidecar protocol's `^[a-z0-9][a-z0-9._-]{0,63}$`. Keep every other
//! dotted string out of this file: `just docs-check` reads its string literals as error codes.

use crate::daemon::RpcError;

/// Longest message kept.
const MAX_MESSAGE: usize = 2048;

/// What went wrong, as a stable machine-readable code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupErrorCode {
    BadRequest,
    DaemonUnavailable,
    DaemonError,
    NotMember,
    PeerOffline,
    Pending,
    NotFound,
    Integrity,
    TooLarge,
    Config,
    PairFailed,
    Io,
}

impl GroupErrorCode {
    /// Every code, in documentation order.
    pub const ALL: [GroupErrorCode; 12] = [
        GroupErrorCode::BadRequest,
        GroupErrorCode::DaemonUnavailable,
        GroupErrorCode::DaemonError,
        GroupErrorCode::NotMember,
        GroupErrorCode::PeerOffline,
        GroupErrorCode::Pending,
        GroupErrorCode::NotFound,
        GroupErrorCode::Integrity,
        GroupErrorCode::TooLarge,
        GroupErrorCode::Config,
        GroupErrorCode::PairFailed,
        GroupErrorCode::Io,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            GroupErrorCode::BadRequest => "group.bad-request",
            GroupErrorCode::DaemonUnavailable => "group.daemon-unavailable",
            GroupErrorCode::DaemonError => "group.daemon-error",
            GroupErrorCode::NotMember => "group.not-member",
            GroupErrorCode::PeerOffline => "group.peer-offline",
            GroupErrorCode::Pending => "group.pending",
            GroupErrorCode::NotFound => "group.not-found",
            GroupErrorCode::Integrity => "group.integrity",
            GroupErrorCode::TooLarge => "group.too-large",
            GroupErrorCode::Config => "group.config",
            GroupErrorCode::PairFailed => "group.pair-failed",
            GroupErrorCode::Io => "group.io",
        }
    }

    /// Whether the same call may succeed later without user action.
    pub fn retryable(self) -> bool {
        matches!(
            self,
            GroupErrorCode::DaemonUnavailable
                | GroupErrorCode::PeerOffline
                | GroupErrorCode::Pending
        )
    }
}

/// An error with a code and a human-readable message.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{}: {message}", code.as_str())]
pub struct GroupError {
    pub code: GroupErrorCode,
    pub message: String,
}

macro_rules! constructors {
    ($($name:ident => $code:ident),* $(,)?) => {
        $(
            pub fn $name(message: impl Into<String>) -> Self {
                Self::new(GroupErrorCode::$code, message)
            }
        )*
    };
}

impl GroupError {
    pub fn new(code: GroupErrorCode, message: impl Into<String>) -> Self {
        let mut message = message.into();
        if message.len() > MAX_MESSAGE {
            let mut end = MAX_MESSAGE;
            while !message.is_char_boundary(end) {
                end -= 1;
            }
            message.truncate(end);
        }
        Self { code, message }
    }

    constructors! {
        bad_request => BadRequest,
        daemon_unavailable => DaemonUnavailable,
        daemon_error => DaemonError,
        not_member => NotMember,
        peer_offline => PeerOffline,
        pending => Pending,
        not_found => NotFound,
        integrity => Integrity,
        too_large => TooLarge,
        config => Config,
        pair_failed => PairFailed,
        io => Io,
    }
}

impl From<RpcError> for GroupError {
    fn from(err: RpcError) -> Self {
        let code = match &err {
            RpcError::Unavailable(_) | RpcError::Rpc { code: -32003, .. } => {
                GroupErrorCode::DaemonUnavailable
            }
            RpcError::Rpc {
                code: -32004 | -32002,
                ..
            } => GroupErrorCode::PairFailed,
            RpcError::Rpc { .. } => GroupErrorCode::DaemonError,
        };
        GroupError::new(code, err.to_string())
    }
}

impl From<std::io::Error> for GroupError {
    fn from(err: std::io::Error) -> Self {
        GroupError::io(err.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn protocol_shaped(code: &str) -> bool {
        let bytes = code.as_bytes();
        (1..=64).contains(&bytes.len())
            && (bytes[0].is_ascii_lowercase() || bytes[0].is_ascii_digit())
            && bytes.iter().all(|b| {
                b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'-')
            })
    }

    #[test]
    fn codes_are_protocol_shaped_prefixed_and_unique() {
        let mut seen = std::collections::HashSet::new();
        for code in GroupErrorCode::ALL {
            let text = code.as_str();
            assert!(protocol_shaped(text), "{text}");
            assert!(text.starts_with("group."), "{text}");
            assert!(seen.insert(text), "duplicate {text}");
        }
    }

    #[test]
    fn only_three_are_retryable() {
        let retryable: Vec<_> = GroupErrorCode::ALL
            .into_iter()
            .filter(|c| c.retryable())
            .collect();
        assert_eq!(
            retryable,
            [
                GroupErrorCode::DaemonUnavailable,
                GroupErrorCode::PeerOffline,
                GroupErrorCode::Pending
            ]
        );
    }

    #[test]
    fn display_and_truncation() {
        let err = GroupError::pending("pull started");
        assert_eq!(err.to_string(), "group.pending: pull started");
        let long = GroupError::io("é".repeat(MAX_MESSAGE));
        assert!(long.message.len() <= MAX_MESSAGE);
    }

    #[test]
    fn rpc_errors_map_to_codes() {
        let rpc = |code| {
            GroupError::from(RpcError::Rpc {
                code,
                message: "m".into(),
            })
            .code
        };
        let lost = GroupError::from(RpcError::Unavailable("gone".into()));
        assert_eq!(lost.code, GroupErrorCode::DaemonUnavailable);
        assert_eq!(rpc(-32003), GroupErrorCode::DaemonUnavailable);
        assert_eq!(rpc(-32004), GroupErrorCode::PairFailed);
        assert_eq!(rpc(-32002), GroupErrorCode::PairFailed);
        assert_eq!(rpc(-32602), GroupErrorCode::DaemonError);
        let kept = GroupError::from(RpcError::Rpc {
            code: -32005,
            message: "forbidden".into(),
        });
        assert!(kept.message.contains("-32005") && kept.message.contains("forbidden"));
    }
}
