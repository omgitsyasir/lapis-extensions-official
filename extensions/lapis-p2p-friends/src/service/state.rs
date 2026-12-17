//! What the service remembers between events (one lock, never held across an await).

use std::collections::{BTreeMap, BTreeSet};

use super::status::Status;
use crate::channel::PeerId;

pub struct State {
    /// The device id last announced in `friend.transportIds`.
    pub announced_id: Option<PeerId>,
    /// Peers named in a send, received from, or accepted through a pairing.
    pub scope: BTreeSet<PeerId>,
    /// Own devices (role `full` or `admin`), refreshed from the peer list.
    pub own: BTreeSet<PeerId>,
    /// The last state reported in `friend.peerSeen`, per peer.
    pub reported: BTreeMap<PeerId, Reported>,
    pub status: Status,
    /// Sends may use the app channel (the session started and has app messages).
    pub ready: bool,
    /// Notifications dropped because the host did not keep up.
    pub dropped: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reported {
    pub online: bool,
    pub last_seen_at_ms: Option<u64>,
}

impl State {
    pub fn new() -> Self {
        Self {
            announced_id: None,
            scope: BTreeSet::new(),
            own: BTreeSet::new(),
            reported: BTreeMap::new(),
            status: Status::starting(),
            ready: false,
            dropped: 0,
        }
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
