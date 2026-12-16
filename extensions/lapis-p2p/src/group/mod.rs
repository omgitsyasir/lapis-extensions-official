//! The device-group Remote library (P5-ext-02a, membership from P5-ext-02b): a sync,
//! pass-driven library that keeps an op log and content-addressed blobs in step across the
//! user's own devices over the lapis-p2p daemon v0.1.0 API as it is today.
//!
//! - Each device publishes an immutable share `lapis-sync` (heads, index pages, op batches,
//!   blob-index deltas, blobs) under `<dataDir>/group/share/`.
//! - Pairing is owned by the host (the launcher): every paired peer with role `full` or
//!   `admin` is a member, read live from `v1.peers.list`. No membership record is kept.
//! - After a push, a tiny hint file is sent to each online member; the receiver's mailbox
//!   scan learns the newest head seq and pulls single files with `v1.transfer.pull`.
//! - [`GroupStore`] mirrors the `Store` API of `lapis-remote-store`; [`remote::GroupRemote`]
//!   adapts it to the Remote protocol's instance model.
//!
//! Design and limits: `docs/reference/lapis-p2p/group.md`. The JSON-RPC wire layer and the
//! binary are the `lapis-p2p-sync` package (`extensions/lapis-p2p-sync`).

use std::path::PathBuf;
use std::time::Duration;

pub mod admit;
pub mod cursor;
pub mod driver;
pub mod driver_hints;
pub mod engine;
pub mod error;
pub mod fsx;
pub mod hints;
pub mod ids;
pub mod layout;
pub mod membership;
pub mod outbox;
pub mod outbox_blobs;
pub mod peer_state;
pub mod remote;
pub mod share;
pub mod status;
pub mod store;
pub mod store_blobs;

pub use error::{GroupError, GroupErrorCode};
pub use membership::{Member, Membership};
pub use remote::{
    DaemonSource, GetOutcome, GroupRemote, Opener, RemoteEvent, RemoteFailure, RemoteTiming,
    StatusKind, StatusView,
};
pub use status::{GroupStatus, MemberState, MemberView};
pub use store::{GroupStore, OpBatch, PassReport, PullResult, PutOutcome};

/// Every result of this module.
pub type Result<T> = std::result::Result<T, GroupError>;

/// The share every device publishes.
pub const SHARE_NAME: &str = "lapis-sync";
/// The reverse-DNS key of the membership record P5-ext-02a kept under the daemon config's
/// `extensions`. Membership is no longer stored; a leftover record is deleted on open.
pub const LEGACY_CONFIG_KEY: &str = "dev.lapis.sync";
/// [`LEGACY_CONFIG_KEY`] as an RFC 6901 pointer (the key contains dots).
pub const LEGACY_CONFIG_PATH: &str = "/extensions/dev.lapis.sync";
/// Ops per full index page.
pub const INDEX_PAGE: u64 = 256;
/// The file-name prefix of push hints.
pub const HINT_PREFIX: &str = "lapis-sync-";
/// The event types the group subscribes to.
pub const EVENT_TYPES: [&str; 3] = ["peer.*", "transfer.*", "events.dropped"];

/// Whether a daemon peer role makes the peer a group member (`full` or `admin`).
pub fn is_member_role(role: &str) -> bool {
    matches!(role, "full" | "admin")
}

/// Size, count and time limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub max_batch_bytes: u64,
    pub max_blob_bytes: u64,
    pub max_pull_batches: usize,
    pub max_has_blobs: usize,
    /// Heads, index pages and blob-index deltas.
    pub max_meta_bytes: u64,
    pub max_hint_bytes: u64,
    /// Receive-folder entries looked at per pass.
    pub max_mailbox_entries: usize,
    pub keep_heads: usize,
    pub head_grace: Duration,
    pub max_inflight_per_peer: usize,
    pub max_new_pulls_per_pass: usize,
    pub max_ops_per_pass: usize,
    pub stale_after: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_batch_bytes: 16 * 1024 * 1024,
            max_blob_bytes: 256 * 1024 * 1024,
            max_pull_batches: 256,
            max_has_blobs: 1024,
            max_meta_bytes: 1024 * 1024,
            max_hint_bytes: 4096,
            max_mailbox_entries: 1024,
            keep_heads: 16,
            head_grace: Duration::from_secs(3600),
            max_inflight_per_peer: 4,
            max_new_pulls_per_pass: 16,
            max_ops_per_pass: 256,
            stale_after: Duration::from_secs(120),
        }
    }
}

/// What [`GroupStore::open`] needs besides the daemon.
#[derive(Debug, Clone)]
pub struct GroupConfig {
    /// The extension data folder; the group lives in `<data_dir>/group/`.
    pub data_dir: PathBuf,
    /// This device's id (as the daemon reports it).
    pub self_id: String,
    pub self_name: String,
    /// The engine's device id (`initialize.deviceId`), published in every head.
    pub engine_device_id: Option<String>,
    pub limits: Limits,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_limits_are_pinned() {
        let l = Limits::default();
        assert_eq!(l.max_batch_bytes, 16 << 20);
        assert_eq!(l.max_blob_bytes, 256 << 20);
        assert_eq!((l.max_pull_batches, l.max_has_blobs), (256, 1024));
        assert_eq!((l.max_meta_bytes, l.max_hint_bytes), (1 << 20, 4096));
        assert_eq!(l.max_mailbox_entries, 1024);
        assert_eq!(l.keep_heads, 16);
        assert_eq!(l.head_grace, Duration::from_secs(3600));
        assert_eq!((l.max_inflight_per_peer, l.max_new_pulls_per_pass), (4, 16));
        assert_eq!(l.max_ops_per_pass, 256);
        assert_eq!(l.stale_after, Duration::from_secs(120));
    }

    #[test]
    fn names_are_valid() {
        assert!(ids::valid_share_name(SHARE_NAME));
        assert_eq!(
            LEGACY_CONFIG_PATH,
            format!("/extensions/{LEGACY_CONFIG_KEY}")
        );
        assert!(is_member_role("full") && is_member_role("admin"));
        assert!(!is_member_role("restricted") && !is_member_role(""));
    }
}
