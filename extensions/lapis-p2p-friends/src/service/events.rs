//! The event loop of a session.
//!
//! Besides the daemon's events it sends the state notifications again after the host queue was
//! full, reads a peer list that could not be read again (`peer_reads.rs`), looks at the recorded forgets (all of them when it starts, the held back ones every
//! [`RECHECK_EVERY`], due ones at their retry time, one per turn) and writes what the store
//! still lacks. Events come first, but after [`MAX_EVENT_BURST`] in a row one housekeeping
//! pass runs, so a constant stream of events starves nothing. A running retry takes the events
//! that have arrived before each step, so that a new pairing ends a removal (not a block) in time.

use std::collections::VecDeque;

use tokio::sync::mpsc::UnboundedReceiver;
use tokio::time::{sleep_until, Instant};

use super::{Shared, RECHECK_EVERY, RETRY_AFTER};
use crate::channel::{AppChannel, ChannelEvent, Pairing, PeerId};

/// The most events handled in a row before the other work gets a turn.
pub const MAX_EVENT_BURST: u32 = 32;

#[derive(Default)]
struct Turns {
    /// When the state notifications are sent again: a fixed time after one found no room,
    /// which later events do not move.
    due: Option<Instant>,
    /// When the held back removals are looked at again.
    tick: Option<Instant>,
    /// Records to look at, one per turn.
    waiting: VecDeque<PeerId>,
    /// Events taken out early (to find a new pairing) and not handled yet, oldest first.
    held: VecDeque<ChannelEvent>,
}

/// The next event, those already taken out first.
async fn next_event(
    held: &mut VecDeque<ChannelEvent>,
    events: &mut UnboundedReceiver<ChannelEvent>,
) -> Option<ChannelEvent> {
    match held.pop_front() {
        Some(event) => Some(event),
        None => events.recv().await,
    }
}

impl<C: AppChannel, P: Pairing> Shared<C, P> {
    pub(super) async fn event_loop(&self, events: &mut UnboundedReceiver<ChannelEvent>) {
        let mut turns = Turns {
            waiting: self.all_records(),
            ..Turns::default()
        };
        self.save_if_dirty();
        let mut burst = 0;
        loop {
            // A call other than the event stream may have found the daemon gone.
            if !self.lock_state().live {
                return;
            }
            self.arm(&mut turns);
            if burst >= MAX_EVENT_BURST {
                burst = 0;
                self.housekeeping(&mut turns, events).await;
                continue;
            }
            let retry = self.next_retry(&turns.waiting);
            let reread = self.lock_state().peer_reads.retry_at();
            tokio::select! {
                // Events first: a pairing that ends a record is handled before the next look.
                biased;
                event = next_event(&mut turns.held, events) => {
                    let Some(event) = event else { return };
                    if matches!(event, ChannelEvent::Lost) {
                        return;
                    }
                    self.on_event(event, &mut turns.waiting).await;
                    burst += 1;
                    continue;
                }
                () = sleep_until(turns.due.unwrap_or_else(Instant::now)), if turns.due.is_some() => {
                    self.resend_state(&mut turns).await;
                }
                () = sleep_until(turns.tick.unwrap_or_else(Instant::now)), if turns.tick.is_some() => {
                    self.recheck(&mut turns);
                }
                () = sleep_until(retry.unwrap_or_else(Instant::now)), if retry.is_some() => {
                    self.queue_due_retries(&mut turns.waiting);
                }
                () = sleep_until(reread.unwrap_or_else(Instant::now)), if reread.is_some() => {
                    self.resync_seen().await;
                }
                () = self.records_changed.notified() => {}
                () = std::future::ready(()), if !turns.waiting.is_empty() => {
                    self.look_at_next(&mut turns, events).await;
                }
            }
            burst = 0;
        }
    }

    /// Starts and stops the timers.
    fn arm(&self, turns: &mut Turns) {
        let state = self.lock_state();
        if state.dirty {
            turns
                .due
                .get_or_insert_with(|| Instant::now() + RETRY_AFTER);
        } else {
            turns.due = None;
        }
        if state.store_dirty || state.pending.values().any(|r| r.is_deferred()) {
            turns
                .tick
                .get_or_insert_with(|| Instant::now() + RECHECK_EVERY);
        } else {
            turns.tick = None;
        }
    }

    /// One of everything that is due.
    async fn housekeeping(&self, turns: &mut Turns, events: &mut UnboundedReceiver<ChannelEvent>) {
        let now = Instant::now();
        if turns.due.is_some_and(|at| at <= now) {
            self.resend_state(turns).await;
        }
        let reread = self.lock_state().peer_reads.retry_at();
        if reread.is_some_and(|at| at <= now) {
            self.resync_seen().await;
        }
        if turns.tick.is_some_and(|at| at <= now) {
            self.recheck(turns);
        }
        self.queue_due_retries(&mut turns.waiting);
        self.look_at_next(turns, events).await;
        self.save_if_dirty();
    }

    /// The host queue was full: send the latest of every state notification again.
    async fn resend_state(&self, turns: &mut Turns) {
        turns.due = None;
        self.lock_state().dirty = false;
        self.announce_pending();
        self.resend_status();
        self.resync_seen().await;
    }

    fn recheck(&self, turns: &mut Turns) {
        turns.tick = None;
        self.save_if_dirty();
        let state = self.lock_state();
        for (peer, record) in &state.pending {
            if record.is_deferred() && !turns.waiting.contains(peer) {
                turns.waiting.push_back(peer.clone());
            }
        }
    }

    async fn look_at_next(&self, turns: &mut Turns, events: &mut UnboundedReceiver<ChannelEvent>) {
        let Some(peer) = turns.waiting.pop_front() else {
            return;
        };
        let held = &mut turns.held;
        let mut ended = || {
            self.take_pairings(events, held);
            self.record_of(&peer).is_none()
        };
        self.reconcile(&peer, &mut ended).await;
    }

    /// Handles the pairings among the events that have arrived; the others keep their order.
    fn take_pairings(
        &self,
        events: &mut UnboundedReceiver<ChannelEvent>,
        held: &mut VecDeque<ChannelEvent>,
    ) {
        while let Ok(event) = events.try_recv() {
            match event {
                ChannelEvent::Paired(peer) => self.drop_removal(&peer),
                other => held.push_back(other),
            }
        }
    }

    async fn on_event(&self, event: ChannelEvent, waiting: &mut VecDeque<PeerId>) {
        match event {
            ChannelEvent::Message(incoming) => self.on_message(incoming).await,
            ChannelEvent::PeerOnline(peer) => self.on_peer_state(&peer, true).await,
            ChannelEvent::PeerOffline(peer) => self.on_peer_state(&peer, false).await,
            ChannelEvent::PeersChanged => self.resync_seen().await,
            ChannelEvent::Delivered { device_id, .. } | ChannelEvent::Expired { device_id, .. } => {
                let held = self.record_of(&device_id).is_some_and(|r| r.is_deferred());
                if held && !waiting.contains(&device_id) {
                    waiting.push_back(device_id);
                }
            }
            // The inviting side of a new pairing learns of the peer here.
            ChannelEvent::Paired(peer) => {
                self.drop_removal(&peer);
                self.resync_seen().await;
            }
            // `Lost` ends the loop before it gets here.
            ChannelEvent::Denied { .. } | ChannelEvent::Lost => {}
        }
    }
}
