//! lapis-p2p's numeric codes for app sends.
//!
//! Kept out of `wire.rs` and `error.rs`: docs-check reads `const X: i64 = -32xxx` there as
//! wire codes of this extension, and these are the daemon's.

use super::types::SendError;

pub const NOT_CONNECTED: i64 = -32003;
pub const NOT_AVAILABLE: i64 = -32005;
pub const QUEUE_FULL: i64 = -32002;
pub const INVALID: i64 = -32602;
pub const PAIR_WRONG_CODE: i64 = -32004;

impl SendError {
    /// Maps a daemon error code of `app.send` to its variant.
    pub fn from_code(code: i64, message: impl Into<String>) -> Self {
        let message = message.into();
        match code {
            NOT_CONNECTED => SendError::NotConnected(message),
            NOT_AVAILABLE => SendError::TopicUnavailable(message),
            QUEUE_FULL => SendError::QueueFull(message),
            INVALID => SendError::Invalid(message),
            code => SendError::Other { code, message },
        }
    }

    /// Maps a code with the typed `error.data.reason` of the daemon (v0.2.0); an unknown or
    /// missing reason falls back to [`SendError::from_code`].
    pub fn from_reason(code: i64, reason: Option<&str>, message: impl Into<String>) -> Self {
        let message = message.into();
        match reason {
            Some("peer-unsupported") => SendError::PeerUnsupported(message),
            Some("no-ack") => SendError::NoAck(message),
            Some("no-receiver") => SendError::NoReceiver(message),
            Some("rate-limited") => SendError::RateLimited(message),
            Some("not-found") => SendError::NotFound(message),
            Some("unknown-peer") => SendError::UnknownPeer(message),
            _ => Self::from_code(code, message),
        }
    }

    /// The typed `error.data.reason`, when the error has one.
    pub fn reason(&self) -> Option<&'static str> {
        match self {
            SendError::NotConnected(_) => Some("peer-not-connected"),
            SendError::PeerUnsupported(_) => Some("peer-unsupported"),
            SendError::NoAck(_) => Some("no-ack"),
            SendError::NoReceiver(_) => Some("no-receiver"),
            SendError::TopicUnavailable(_) => Some("topic-not-available"),
            SendError::RateLimited(_) => Some("rate-limited"),
            SendError::QueueFull(_) => Some("queue-full"),
            SendError::Invalid(_) => Some("invalid"),
            SendError::UnknownPeer(_) => Some("unknown-peer"),
            SendError::NotFound(_) => Some("not-found"),
            SendError::Unavailable | SendError::Other { .. } => None,
        }
    }

    /// The daemon code, when there is one.
    pub fn code(&self) -> Option<i64> {
        match self {
            SendError::NotConnected(_)
            | SendError::PeerUnsupported(_)
            | SendError::NoAck(_)
            | SendError::NoReceiver(_) => Some(NOT_CONNECTED),
            SendError::TopicUnavailable(_) => Some(NOT_AVAILABLE),
            SendError::QueueFull(_) | SendError::RateLimited(_) => Some(QUEUE_FULL),
            SendError::Invalid(_) | SendError::UnknownPeer(_) | SendError::NotFound(_) => {
                Some(INVALID)
            }
            SendError::Unavailable => None,
            SendError::Other { code, .. } => Some(*code),
        }
    }
}
