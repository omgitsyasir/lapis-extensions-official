//! `friend.peerSeen`: which peers are reported and when.
//!
//! Scope: peers named in a send, received from or accepted through a pairing in this process
//! life, every peer whose role is `full` or `admin` (own devices), and every listed peer
//! reported online, whatever its role; a peer that entered the scope stays, so that it is
//! later reported offline too. No peer is left online with core: what core was told is kept
//! across sessions, and an offline report is owed for every online one when the connection is
//! lost, the service stops, the peer is removed or a peer list no longer names it (also while
//! its forget is not finished). Online is reported only for a listed peer of a live session
//! with no unfinished forget; after that only changes.

use std::time::Duration;

use tokio::time::Instant;

use super::state::Reported;
use super::{Notification, Shared};
use crate::channel::{AppChannel, ChannelError, Pairing, PeerId, PeerInfo};
use crate::contract::notify::PeerSeenParams;
use crate::contract::TransportId;

/// How long [`Shared::flush_owed`] waits for the host to take the last reports.
const FLUSH_WITHIN: Duration = Duration::from_secs(1);

fn params(peer: &PeerId, online: bool, last_seen_at_ms: Option<u64>) -> PeerSeenParams {
    PeerSeenParams {
        transport: TransportId::p2p(peer),
        online,
        last_seen_at_ms,
    }
}

impl<C, P> Shared<C, P> {
    pub(super) fn seen_epoch(&self) -> u64 {
        self.lock_state().epoch
    }

    /// The peer list is to be read again shortly by the event loop.
    fn resync_later(&self) {
        self.mark_dirty();
        self.records_changed.notify_one();
    }

    /// Adds `peer` to the scope and, when its listed state is known, reports it. `epoch` is
    /// from before the list was read: a stale list reports nothing.
    pub(super) fn track(&self, peer: &PeerId, known: Option<(bool, Option<u64>)>, epoch: u64) {
        let stale = {
            let mut state = self.lock_state();
            if state.is_pending(peer) {
                return;
            }
            state.scope.insert(peer.clone());
            let stale = !state.live || state.epoch != epoch;
            if !stale && known.is_some() {
                state.listed.insert(peer.clone());
            }
            stale
        };
        if stale {
            self.resync_later();
        } else if let Some((online, last_seen)) = known {
            self.report(peer, online, last_seen);
        }
    }

    /// A peer that just wrote to us is online, if the last list names it.
    pub(super) fn track_sender(&self, peer: &PeerId) {
        let listed = {
            let mut state = self.lock_state();
            if state.is_pending(peer) {
                return;
            }
            state.scope.insert(peer.clone());
            state.listed.contains(peer)
        };
        if listed {
            self.report(peer, true, None);
        } else {
            self.resync_later();
        }
    }

    /// Reports a state unless it is the one already reported. An event carries no last-seen
    /// time, so an unchanged online flag stays quiet. The state is recorded as reported only
    /// once the notification is queued; otherwise the next re-read sends it. Without a live
    /// session, or with an unfinished forget, only an owed offline report is sent.
    pub(super) fn report(&self, peer: &PeerId, online: bool, last_seen: Option<u64>) {
        {
            let mut state = self.lock_state();
            let unsettled = !state.live || state.is_pending(peer);
            if unsettled && (online || !state.told_online(peer)) {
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
        if self.emit(Notification::PeerSeen(params(peer, online, last_seen))) {
            self.record_told(peer, online, last_seen);
        } else {
            self.mark_dirty();
        }
    }

    fn record_told(&self, peer: &PeerId, online: bool, last_seen_at_ms: Option<u64>) {
        let told = Reported {
            online,
            last_seen_at_ms,
        };
        self.lock_state().reported.insert(peer.clone(), told);
    }

    /// Reports `peer` offline if core was last told it is online.
    pub(super) fn report_gone(&self, peer: &PeerId) {
        if self.lock_state().told_online(peer) {
            self.report(peer, false, None);
            // A full queue: the event loop is to send it again.
            self.records_changed.notify_one();
        }
    }

    /// The peers core was last told are online.
    fn told_online(&self) -> Vec<PeerId> {
        let state = self.lock_state();
        let online = state.reported.iter().filter(|(_, r)| r.online);
        online.map(|(peer, _)| peer.clone()).collect()
    }

    /// The daemon connection is gone: nothing is known to be online any more.
    pub(super) fn mark_lost(&self) {
        {
            let mut state = self.lock_state();
            state.live = false;
            state.epoch += 1;
            state.listed.clear();
        }
        self.report_owed();
    }

    /// A call found the daemon gone: the event loop is told, so that it reconnects.
    pub(super) fn peers_lost(&self) {
        self.mark_lost();
        self.records_changed.notify_one();
    }

    /// Without a live session: reports offline whoever is still online with core.
    pub(super) fn report_owed(&self) {
        for peer in self.told_online() {
            self.report(&peer, false, None);
        }
    }

    /// The service stops: waits a moment for room for the reports still owed.
    pub(super) async fn flush_owed(&self) {
        let send = async {
            for peer in self.told_online() {
                let note = Notification::PeerSeen(params(&peer, false, None));
                if self.notices.send(note).await.is_err() {
                    break;
                }
                self.record_told(&peer, false, None);
            }
        };
        let _ = tokio::time::timeout(FLUSH_WITHIN, send).await;
    }
}

impl<C: AppChannel, P: Pairing> Shared<C, P> {
    /// Reads the peer list, refreshes the own devices and reports every change.
    pub(super) async fn resync_seen(&self) {
        if let Some(peers) = self.read_peers().await {
            self.apply_peers(&peers);
        }
    }

    /// The peer list of a live session, read again when it became stale meanwhile: a list from
    /// before a removal or an event must not undo it.
    async fn read_peers(&self) -> Option<Vec<PeerInfo>> {
        loop {
            let epoch = {
                let state = self.lock_state();
                if !state.live {
                    return None;
                }
                state.epoch
            };
            match self.channel.peers().await {
                Ok(peers) => {
                    let (recovered, daemon_back, current) = {
                        let mut state = self.lock_state();
                        // A live session that read the peers is fully up.
                        let daemon_back = state.live && state.daemon_log.succeeded();
                        let recovered = state.peer_reads.succeeded();
                        (recovered, daemon_back, state.epoch == epoch)
                    };
                    if daemon_back {
                        self.log("the lapis-p2p daemon is usable again");
                    }
                    if recovered {
                        self.log("the peers can be read again");
                    }
                    if current {
                        return Some(peers);
                    }
                }
                Err(e) => {
                    if self.lock_state().peer_reads.failed(Instant::now()) {
                        self.log(&format!("could not read the peers: {e}"));
                    }
                    if matches!(e, ChannelError::Unavailable) {
                        self.peers_lost();
                    }
                    return None;
                }
            }
        }
    }

    fn apply_peers(&self, peers: &[PeerInfo]) {
        {
            let mut state = self.lock_state();
            state.epoch += 1;
            state.own = peers
                .iter()
                .filter(|p| p.role.is_own())
                .map(|p| p.device_id.clone())
                .collect();
            state.listed = peers.iter().map(|p| p.device_id.clone()).collect();
        }
        for peer in peers {
            let known = {
                let state = self.lock_state();
                state.in_scope(&peer.device_id) || state.told_online(&peer.device_id)
            };
            if known || peer.online {
                self.report(&peer.device_id, peer.online, peer.last_seen_at_ms);
            }
        }
        for peer in self.told_online() {
            if !self.lock_state().listed.contains(&peer) {
                self.report(&peer, false, None);
            }
        }
    }

    /// A peer went online or offline. Online counts only for a listed peer; the event's flag
    /// counts, the list may still say offline.
    pub(super) async fn on_peer_state(&self, peer: &PeerId, online: bool) {
        let (in_scope, listed, pending, told) = {
            let mut state = self.lock_state();
            state.epoch += 1;
            (
                state.in_scope(peer),
                state.listed.contains(peer),
                state.is_pending(peer),
                state.told_online(peer),
            )
        };
        if !online {
            if in_scope || told {
                self.report(peer, false, None);
            }
        } else if in_scope && listed {
            self.report(peer, true, None);
        } else if !pending {
            let Some(peers) = self.read_peers().await else {
                return;
            };
            if let Some(info) = peers.iter().find(|p| &p.device_id == peer) {
                self.report(peer, true, info.last_seen_at_ms);
            }
        }
    }
}
