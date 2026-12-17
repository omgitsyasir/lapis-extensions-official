//! `friend.peerSeen`: which peers are reported and when.
//!
//! Scope (decision Q8): peers named in a send, received from or accepted through a pairing in
//! this process life, plus every peer whose role is `full` or `admin` (own devices). A snapshot
//! of every in-scope peer is sent at the start of each session; afterwards only changes. A
//! peer whose forget is not finished is neither added nor reported.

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
            let state = self.lock_state();
            if state.is_pending(peer) {
                return;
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

    /// Reads the peer list, refreshes the own devices and reports every in-scope change.
    pub(super) async fn resync_seen(&self) {
        match self.channel.peers().await {
            Ok(peers) => self.apply_peers(&peers),
            Err(e) => self.log(&format!("could not read the peers: {e}")),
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
            if in_scope {
                self.report(&peer.device_id, peer.online, peer.last_seen_at_ms);
            }
        }
    }

    /// A peer went online or offline.
    pub(super) fn on_peer_state(&self, peer: &PeerId, online: bool) {
        let in_scope = self.lock_state().in_scope(peer);
        if in_scope {
            self.report(peer, online, None);
        }
    }
}
