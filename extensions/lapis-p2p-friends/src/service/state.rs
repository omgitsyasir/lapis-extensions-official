//! What the service remembers between events (one lock, never held across an await).

use std::collections::{BTreeMap, BTreeSet};

use tokio::time::Instant;

use super::forget_store::Records;
use super::peer_reads::{LogGate, PeerReads};
use super::status::Status;
use crate::channel::PeerId;

pub struct State {
    /// The device id the daemon has now (what `friend.transportIds` must say).
    pub local_id: Option<PeerId>,
    /// The device id last announced in `friend.transportIds` (recorded only once queued).
    pub announced_id: Option<PeerId>,
    /// Peers named in a send, received from, accepted through a pairing, or reported online.
    pub scope: BTreeSet<PeerId>,
    /// Own devices (role `full` or `admin`), refreshed from the peer list.
    pub own: BTreeSet<PeerId>,
    /// A session has subscribed and its daemon connection is not known to be lost.
    pub live: bool,
    /// The peers of the last applied peer list.
    pub listed: BTreeSet<PeerId>,
    /// What core was last told in `friend.peerSeen`, per peer, across sessions.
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
    /// Forgets that are not finished (see `forget.rs`).
    pub pending: Records,
    /// For due records: failed tries in a row and the time of the next one.
    pub retry: BTreeMap<PeerId, (u32, Instant)>,
    /// `friend.forgetPeer` requests read and not yet answered or dropped, per peer.
    pub asked: BTreeMap<PeerId, u32>,
    /// `friend.forgetPeer` blocks asked in this process life, per peer.
    pub blocks_asked: BTreeMap<PeerId, u64>,
    /// The records on disk are older than those here.
    pub store_dirty: bool,
    /// The log already says that held back forgets are in memory only.
    pub memory_noted: bool,
    /// Counts removals, losses, applied lists and peer events: a peer list read across one
    /// is stale.
    pub epoch: u64,
    /// Failed peer-list reads since the last successful one, across sessions.
    pub peer_reads: PeerReads,
    /// The "daemon is not usable" line, across sessions.
    pub daemon_log: LogGate,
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
            live: false,
            listed: BTreeSet::new(),
            reported: BTreeMap::new(),
            status: Status::starting(),
            status_sent: None,
            dirty: false,
            ready: false,
            dropped: 0,
            pending: Records::new(),
            retry: BTreeMap::new(),
            asked: BTreeMap::new(),
            blocks_asked: BTreeMap::new(),
            store_dirty: false,
            memory_noted: false,
            epoch: 0,
            peer_reads: PeerReads::default(),
            daemon_log: LogGate::default(),
        }
    }

    /// A removed peer leaves the scope. What was reported stays, so that an offline report
    /// is still owed if it was online.
    pub fn forget(&mut self, peer: &PeerId) {
        self.scope.remove(peer);
        self.own.remove(peer);
        self.listed.remove(peer);
        self.epoch += 1;
    }

    /// Whether a forget of `peer` is not finished.
    pub fn is_pending(&self, peer: &PeerId) -> bool {
        self.pending.contains_key(peer)
    }

    /// Whether core was last told that `peer` is online.
    pub fn told_online(&self, peer: &PeerId) -> bool {
        self.reported.get(peer).is_some_and(|r| r.online)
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
