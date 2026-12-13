//! Errors the sidecar answers with (DESIGN section 7).

/// JSON-RPC error code for sidecar failures.
pub const RPC_CODE: i64 = -32000;

const DAEMON_ACTION: &str = "Open Lapis and check that the P2P extension is enabled and running.";
const SHARE_ACTION: &str = "Ask your friend to offer the game again.";
const PEER_ACTION: &str = "Ask your friend to open Lapis, then resume.";

/// A failed acquire: `data.code`, `retryable` and an optional `action` for the player.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{code}: {message}")]
pub struct AcquireError {
    pub code: &'static str,
    pub message: String,
    pub retryable: bool,
    pub action: Option<&'static str>,
}

fn make(
    code: &'static str,
    message: impl Into<String>,
    retryable: bool,
    action: Option<&'static str>,
) -> AcquireError {
    AcquireError {
        code,
        message: message.into(),
        retryable,
        action,
    }
}

impl AcquireError {
    pub fn bad_request(message: impl Into<String>) -> Self {
        make("p2p.bad-request", message, false, None)
    }
    pub fn no_offer(message: impl Into<String>) -> Self {
        make("p2p.no-offer", message, false, None)
    }
    pub fn bad_offer(message: impl Into<String>) -> Self {
        make("p2p.bad-offer", message, false, None)
    }
    pub fn daemon_unavailable(message: impl Into<String>) -> Self {
        make("p2p.daemon-unavailable", message, true, Some(DAEMON_ACTION))
    }
    pub fn share_unavailable(message: impl Into<String>) -> Self {
        make("p2p.share-unavailable", message, false, Some(SHARE_ACTION))
    }
    pub fn source_changed(message: impl Into<String>) -> Self {
        make("p2p.source-changed", message, true, None)
    }
    pub fn cancelled_by_peer(message: impl Into<String>) -> Self {
        make("p2p.cancelled-by-peer", message, false, None)
    }
    pub fn disk(message: impl Into<String>) -> Self {
        make("p2p.disk", message, false, None)
    }
    pub fn transfer_failed(message: impl Into<String>) -> Self {
        make("p2p.transfer-failed", message, true, None)
    }
    pub fn cancelled() -> Self {
        make("p2p.cancelled", "the transfer was cancelled", true, None)
    }
    pub fn peer_offline() -> Self {
        make(
            "p2p.peer-offline",
            "your friend has been offline too long",
            true,
            Some(PEER_ACTION),
        )
    }
    pub fn overlay_present(message: impl Into<String>) -> Self {
        make("p2p.overlay-present", message, true, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_match_the_protocol_pattern() {
        let all = [
            AcquireError::bad_request("x"),
            AcquireError::no_offer("x"),
            AcquireError::bad_offer("x"),
            AcquireError::daemon_unavailable("x"),
            AcquireError::share_unavailable("x"),
            AcquireError::source_changed("x"),
            AcquireError::cancelled_by_peer("x"),
            AcquireError::disk("x"),
            AcquireError::transfer_failed("x"),
            AcquireError::cancelled(),
            AcquireError::peer_offline(),
            AcquireError::overlay_present("x"),
        ];
        for e in all {
            let ok = !e.code.is_empty()
                && e.code.len() <= 64
                && e.code
                    .starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
                && e.code
                    .bytes()
                    .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'.' | b'_' | b'-'));
            assert!(ok, "{}", e.code);
        }
    }
}
