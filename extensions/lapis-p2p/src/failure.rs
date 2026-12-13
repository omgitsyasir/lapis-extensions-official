//! Maps a daemon failure to an [`AcquireError`] (DESIGN section 7, step 8).

use crate::error::AcquireError;

const MAX_MESSAGE: usize = 8 * 1024;

const DISK_MARKERS: &[&str] = &[
    "no space left",
    "not enough space",
    "disk full",
    "read-only file system",
    "permission denied",
    "access is denied",
];

fn cut(reason: &str) -> String {
    let mut end = reason.len().min(MAX_MESSAGE);
    while !reason.is_char_boundary(end) {
        end -= 1;
    }
    let text = reason[..end].trim();
    if text.is_empty() {
        "the transfer failed".to_owned()
    } else {
        text.to_owned()
    }
}

/// `state` is the daemon's transfer state, `reason` its error text.
pub fn classify(state: &str, reason: &str, we_cancelled: bool) -> AcquireError {
    let lower = reason.to_lowercase();
    let message = cut(reason);
    if lower.contains("share not available") {
        AcquireError::share_unavailable(message)
    } else if ["source changed", "different content", "mismatch"]
        .iter()
        .any(|m| lower.contains(m))
    {
        AcquireError::source_changed(message)
    } else if matches!(state, "rejected" | "cancelled") && !we_cancelled {
        AcquireError::cancelled_by_peer(message)
    } else if DISK_MARKERS.iter().any(|m| lower.contains(m)) {
        AcquireError::disk(message)
    } else {
        AcquireError::transfer_failed(message)
    }
}

/// True when a `rejected` transfer was killed by lapis-p2p v0.1.0's
/// duplicate-pull race, not by the friend: the puller re-sends a pending pull
/// on connect, the sharer's `newOutgoing` refuses the copy with "transfer: ID
/// in use", and `handleEnd` on the puller appends " by the peer".
pub fn is_id_clash(state: &str, reason: &str) -> bool {
    state == "rejected" && reason.to_lowercase().contains("id in use")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table() {
        let cases = [
            (
                "failed",
                "Share not available",
                false,
                "p2p.share-unavailable",
            ),
            (
                "failed",
                "source changed under us",
                false,
                "p2p.source-changed",
            ),
            (
                "failed",
                "got different content",
                false,
                "p2p.source-changed",
            ),
            ("failed", "hash mismatch", false, "p2p.source-changed"),
            ("rejected", "declined", false, "p2p.cancelled-by-peer"),
            ("cancelled", "", false, "p2p.cancelled-by-peer"),
            ("cancelled", "", true, "p2p.transfer-failed"),
            ("failed", "No space left on device", false, "p2p.disk"),
            ("failed", "Access is denied.", false, "p2p.disk"),
            ("failed", "boom", false, "p2p.transfer-failed"),
        ];
        for (state, reason, we, code) in cases {
            let e = classify(state, reason, we);
            assert_eq!(e.code, code, "{state} {reason}");
            assert!(!e.message.is_empty());
        }
    }

    #[test]
    fn id_clash() {
        let cases = [
            ("rejected", "transfer: ID in use by the peer", true),
            ("rejected", "declined by the peer", false),
            ("failed", "transfer: ID in use", false),
            ("cancelled", "transfer: ID in use by the peer", false),
        ];
        for (state, reason, want) in cases {
            assert_eq!(is_id_clash(state, reason), want, "{state} {reason}");
        }
    }

    #[test]
    fn message_is_cut() {
        let long = "é".repeat(10_000);
        assert!(classify("failed", &long, false).message.len() <= 8 * 1024);
    }
}
