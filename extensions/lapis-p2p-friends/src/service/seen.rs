//! `friend.peerSeen`: which peers are reported and when.
//!
//! Scope: peers named in a send, received from or accepted through a pairing in this process
//! life, every peer whose role is `full` or `admin` (own devices), and every listed peer
//! reported online, whatever its role; a peer that entered the scope stays, so that it is
//! later reported offline too. A snapshot is sent at the start of each session (every
//! connected peer, plus the offline ones already in scope); afterwards only changes. A peer
//! whose forget is not finished is neither added nor reported, an unlisted peer is not added.

use super::state::Reported;
use super::{Notification, Shared};
use crate::channel::{AppChannel, Pairing, PeerId, PeerInfo};
use crate::contract::notify::PeerSeenParams;
use crate::contract::TransportId;

impl<C: AppChannel, P: Pairing> Shared<C, P> {
    /// Adds `peer` to the scope and, when its state is known, reports it.
    pub(super) fn track(&self, peer: &PeerId, known: Option<(bool, Option<u64>)>) {
        {
            let mut state = self.lock_state();
            if state.is_pending(peer) {
                return;
            }
            state.scope.insert(peer.clone());
        }
        if let Some((online, last_seen)) = known {
            self.report(peer, online, last_seen);
        }
    }

    /// Reports a state unless it is the one already reported. An event carries no last-seen
    /// time, so an unchanged online flag stays quiet. The state is recorded as reported only
    /// once the notification is queued; otherwise the next re-read sends it.
    pub(super) fn report(&self, peer: &PeerId, online: bool, last_seen: Option<u64>) {
        {
            let mut state = self.lock_state();
            if state.is_pending(peer) {
                return;
            }
            // Before the unchanged-state return: whoever was online is later reported offline.
            if online {
                state.scope.insert(peer.clone());
            }
            if let Some(previous) = state.reported.get(peer) {
                let same_time = last_seen.is_none() || previous.last_seen_at_ms == last_seen;
                if previous.online == online && same_time {
                    return;
                }
            }
        }
        let sent = self.emit(Notification::PeerSeen(PeerSeenParams {
            transport: TransportId::p2p(peer),
            online,
            last_seen_at_ms: last_seen,
        }));
        if sent {
            self.lock_state().reported.insert(
                peer.clone(),
                Reported {
                    online,
                    last_seen_at_ms: last_seen,
                },
            );
        } else {
            self.mark_dirty();
        }
    }

    /// The start of a session: forget what was reported and send the snapshot.
    pub(super) async fn begin_seen(&self) {
        self.lock_state().reported.clear();
        self.resync_seen().await;
    }

    /// Reads the peer list, refreshes the own devices and reports every change.
    pub(super) async fn resync_seen(&self) {
        if let Some(peers) = self.read_peers().await {
            self.apply_peers(&peers);
        }
    }

    /// The peer list, read again when a peer was removed meanwhile: a list from before the
    /// removal must not bring that peer back into the scope.
    async fn read_peers(&self) -> Option<Vec<PeerInfo>> {
        loop {
            let removals = self.lock_state().removals;
            match self.channel.peers().await {
                Ok(peers) if self.lock_state().removals == removals => return Some(peers),
                Ok(_) => {}
                Err(e) => {
                    self.log(&format!("could not read the peers: {e}"));
                    return None;
                }
            }
        }
    }

    pub(super) fn apply_peers(&self, peers: &[PeerInfo]) {
        {
            let mut state = self.lock_state();
            state.own = peers
                .iter()
                .filter(|p| p.role.is_own())
                .map(|p| p.device_id.clone())
                .collect();
        }
        for peer in peers {
            let in_scope = self.lock_state().in_scope(&peer.device_id);
            if in_scope || peer.online {
                self.report(&peer.device_id, peer.online, peer.last_seen_at_ms);
            }
        }
    }

    /// A peer went online or offline. One not yet in scope is added when it went online and
    /// is listed; the event's flag counts, the list may still say offline.
    pub(super) async fn on_peer_state(&self, peer: &PeerId, online: bool) {
        let (in_scope, pending) = {
            let state = self.lock_state();
            (state.in_scope(peer), state.is_pending(peer))
        };
        if in_scope {
            self.report(peer, online, None);
        } else if online && !pending {
            let Some(peers) = self.read_peers().await else {
                return;
            };
            if let Some(info) = peers.iter().find(|p| &p.device_id == peer) {
                self.report(peer, true, info.last_seen_at_ms);
            }
        }
    }
}
