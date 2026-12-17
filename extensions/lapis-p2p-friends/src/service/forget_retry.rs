//! Looking at the recorded forgets again.
//!
//! A record is tried with a growing delay (`RETRY_BACKOFF_SECONDS`) until the peer is removed,
//! gone or no longer `restricted`. Every record is looked at when a session starts, and a
//! session that cannot start looks too. A record whose request is still in flight is left alone.

use std::collections::VecDeque;
use std::time::Duration;

use tokio::time::Instant;

use super::forget::Outcome;
use super::forget_records::retry_delay;
use super::Shared;
use crate::channel::{AppChannel, Pairing, PeerId};

/// How long after finding another peer operation running a record is looked at again.
const BUSY_RETRY: Duration = Duration::from_secs(1);

impl<C: AppChannel, P: Pairing> Shared<C, P> {
    /// Looks at one record again. Skipped while another peer operation runs, so requests never
    /// wait behind a queue of retries. Leaves no retry time in the past.
    pub(super) async fn reconcile(&self, peer: &PeerId) {
        if self.lock_state().asked.contains_key(peer) {
            return self.try_again_shortly(peer);
        }
        let Ok(_ops) = self.peer_ops.try_lock() else {
            return self.try_again_shortly(peer);
        };
        if !self.lock_state().is_pending(peer) {
            self.lock_state().retry.remove(peer);
            return;
        }
        let fails = self.lock_state().retry.get(peer).map_or(0, |r| r.0);
        if self.forget_now(peer, None).await == Outcome::Failed {
            self.back_off(peer, fails.saturating_add(1));
        }
    }

    fn back_off(&self, peer: &PeerId, fails: u32) {
        let mut state = self.lock_state();
        if state.is_pending(peer) {
            let next = Instant::now() + retry_delay(fails);
            state.retry.insert(peer.clone(), (fails, next));
        }
    }

    fn try_again_shortly(&self, peer: &PeerId) {
        let mut state = self.lock_state();
        if state.is_pending(peer) {
            let next = Instant::now() + BUSY_RETRY;
            state.retry.entry(peer.clone()).or_insert((0, next)).1 = next;
        }
    }

    /// A session that cannot start (topics or subscription) still makes the removals, which
    /// need neither, each once its time has come.
    pub(super) async fn look_without_events(&self) {
        let now = Instant::now();
        let peers: Vec<PeerId> = {
            let state = self.lock_state();
            let waits = |peer: &PeerId| state.retry.get(peer).is_some_and(|r| r.1 > now);
            let pending = state.pending.iter();
            pending.filter(|peer| !waits(peer)).cloned().collect()
        };
        for peer in &peers {
            self.reconcile(peer).await;
        }
        self.save_if_dirty();
    }

    /// A session starts: every record is to be looked at, and the delays start over.
    pub(super) fn all_records(&self) -> VecDeque<PeerId> {
        let mut state = self.lock_state();
        state.retry.clear();
        state.pending.iter().cloned().collect()
    }

    /// The earliest retry of a peer that is not already waiting its turn.
    pub(super) fn next_retry(&self, waiting: &VecDeque<PeerId>) -> Option<Instant> {
        let state = self.lock_state();
        let later = state.retry.iter().filter(|(p, _)| !waiting.contains(p));
        later.map(|(_, (_, at))| *at).min()
    }

    pub(super) fn queue_due_retries(&self, waiting: &mut VecDeque<PeerId>) {
        let now = Instant::now();
        let state = self.lock_state();
        for (peer, (_, at)) in &state.retry {
            if *at <= now && !waiting.contains(peer) {
                waiting.push_back(peer.clone());
            }
        }
    }
}
