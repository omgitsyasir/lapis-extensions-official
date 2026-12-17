//! `friends.*` and `p2p.*` error codes and the error type the service returns.
//!
//! Codes are kebab-case because the sidecar protocol requires `data.code` to match
//! `^[a-z0-9][a-z0-9._-]{0,63}$`. Keep every other dotted string out of this file:
//! `just docs-check` reads its string literals as error codes.

use serde_json::{json, Value};

/// Longest message kept from an I/O or daemon error.
const MAX_MESSAGE: usize = 2048;

/// What went wrong, as a stable machine-readable code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorCode {
    BadRequest,
    TooLarge,
    PairFailed,
    PairRejected,
    Unavailable,
    Busy,
    AppMessagesMissing,
    AppMessagesUnsupportedClient,
    DaemonNotConfigured,
    DaemonUnavailable,
    TopicsFailed,
}

impl ErrorCode {
    /// Every code, in documentation order.
    pub const ALL: [ErrorCode; 11] = [
        ErrorCode::BadRequest,
        ErrorCode::TooLarge,
        ErrorCode::PairFailed,
        ErrorCode::PairRejected,
        ErrorCode::Unavailable,
        ErrorCode::Busy,
        ErrorCode::AppMessagesMissing,
        ErrorCode::AppMessagesUnsupportedClient,
        ErrorCode::DaemonNotConfigured,
        ErrorCode::DaemonUnavailable,
        ErrorCode::TopicsFailed,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            ErrorCode::BadRequest => "friends.bad-request",
            ErrorCode::TooLarge => "friends.too-large",
            ErrorCode::PairFailed => "friends.pair-failed",
            ErrorCode::PairRejected => "friends.pair-rejected",
            ErrorCode::Unavailable => "friends.unavailable",
            ErrorCode::Busy => "friends.busy",
            ErrorCode::AppMessagesMissing => "p2p.app-messages-missing",
            ErrorCode::AppMessagesUnsupportedClient => "p2p.app-messages-unsupported-client",
            ErrorCode::DaemonNotConfigured => "p2p.daemon-not-configured",
            ErrorCode::DaemonUnavailable => "p2p.daemon-unavailable",
            ErrorCode::TopicsFailed => "p2p.topics-failed",
        }
    }

    /// Whether the same call may succeed later without user action (daemon trouble only).
    pub fn retryable(self) -> bool {
        matches!(
            self,
            ErrorCode::Unavailable
                | ErrorCode::Busy
                | ErrorCode::DaemonUnavailable
                | ErrorCode::TopicsFailed
        )
    }
}

/// An error with a code and a human-readable message (never containing message bytes).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{}: {message}", code.as_str())]
pub struct FriendsError {
    pub code: ErrorCode,
    pub message: String,
}

macro_rules! constructors {
    ($($name:ident => $code:ident),* $(,)?) => {
        $(
            pub fn $name(message: impl Into<String>) -> Self {
                Self::new(ErrorCode::$code, message)
            }
        )*
    };
}

impl FriendsError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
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
        too_large => TooLarge,
        pair_failed => PairFailed,
        pair_rejected => PairRejected,
        unavailable => Unavailable,
        busy => Busy,
    }

    /// The `data` member of a JSON-RPC error: `{code, retryable}`.
    pub fn data(&self) -> Value {
        json!({ "code": self.code.as_str(), "retryable": self.code.retryable() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_data_and_truncation() {
        let err = FriendsError::too_large("message over the cap");
        assert_eq!(err.to_string(), "friends.too-large: message over the cap");
        assert_eq!(err.data()["retryable"], false);
        let long = FriendsError::bad_request("é".repeat(MAX_MESSAGE));
        assert!(long.message.len() <= MAX_MESSAGE);
    }
}
