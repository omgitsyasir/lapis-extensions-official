//! The method and notification names of the contract.
//!
//! `src/wire.rs` must spell these as literals (docs-check reads them there); a test checks the
//! two lists agree, so they cannot drift.

/// Requests from core.
pub const ALL_METHODS: [&str; 4] = [
    "friend.send",
    "friend.pairStart",
    "friend.pairAccept",
    "friend.forgetPeer",
];

/// Notifications to core.
pub const ALL_NOTIFICATIONS_OUT: [&str; 3] =
    ["friend.received", "friend.peerSeen", "friend.transportIds"];
