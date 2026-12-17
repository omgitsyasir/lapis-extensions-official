//! What the service remembers between events (one lock, never held across an await).

use std::collections::{BTreeMap, BTreeSet};

use super::forget_store::Deferred;
use super::status::Status;
use crate::channel::PeerId;

pub struct State {
    /// The device id the daemon has now (what `friend.transportIds` must say).
    pub local_id: Option<PeerId>,
    /// The device id last announced in `friend.transportIds` (recorded only once queued).
    pub announced_id: Option<PeerId>,
    /// Peers named in a send, received from, or accepted through a pairing.
    pub scope: BTreeSet<PeerId>,
    /// Own devices (role `full` or `admin`), refreshed from the peer list.
    pub own: BTreeSet<PeerId>,
    /// The last state reported in `friend.peerSeen`, per peer.
    pub reported: BTreeMap<PeerId, Reported>,
    pub status: Status,
    /// The status last sent as `statusChanged` (recorded only once queued).
    pub status_sent: Option<Status>,
    /// A state notification found the host queue full: it is sent again shortly.
    pub dirty: bool,
    /// Sends may use the app channel (the session started and has app messages).
    pub ready: bool,
    /// Notifications dropped because the host did not keep up.
    pub dropped: u64,
    /// Peers to remove once their queued messages are gone (see `forget.rs`).
    pub deferred: Deferred,
    /// The log already says that held back forgets are in memory only.
    pub memory_noted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reported {
    pub online: bool,
    pub last_seen_at_ms: Option<u64>,
}

impl State {
    pub fn new() -> Self {
        Self {
            local_id: None,
            announced_id: None,
            scope: BTreeSet::new(),
            own: BTreeSet::new(),
            reported: BTreeMap::new(),
            status: Status::starting(),
            status_sent: None,
            dirty: false,
            ready: false,
            dropped: 0,
            deferred: Deferred::new(),
            memory_noted: false,
        }
    }

    /// A removed peer leaves the scope; no `friend.peerSeen` is sent for it.
    pub fn forget(&mut self, peer: &PeerId) {
        self.scope.remove(peer);
        self.own.remove(peer);
        self.reported.remove(peer);
    }

    pub fn in_scope(&self, peer: &PeerId) -> bool {
        self.scope.contains(peer) || self.own.contains(peer)
    }
}

impl Default for State {
    fn default() -> Self {
        Self::new()
    }
}
