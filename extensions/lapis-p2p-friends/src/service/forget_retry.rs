//! Looking at the recorded forgets again, and the one removal there is.
//!
//! A due record is tried with a growing delay (`RETRY_BACKOFF_SECONDS`) until the peer is
//! removed, gone, no longer `restricted`, this device itself or, for a `remove`, paired again. A held back one
//! is looked at on events and rechecks. Every record is looked at when a session starts, and a
//! session that cannot start looks too. A record whose request is still in flight is left alone.

use std::collections::VecDeque;
use std::time::Duration;

use tokio::time::Instant;

use super::forget::{Outcome, MAX_CAS_ATTEMPTS};
use super::forget_records::retry_delay;
use super::Shared;
use crate::channel::{AppChannel, Pairing, PeerId, RemoveError, Role, RoleSnapshot};

/// How long after finding another peer operation running a record is looked at again.
const BUSY_RETRY: Duration = Duration::from_secs(1);

/// What the check and removal found.
pub(super) enum Checked {
    Removed,
    /// Not a `restricted` peer (any more): nothing to remove.
    NotContact,
    /// The config changed between every read and removal.
    KeptChanging,
    /// The record was ended meanwhile: nothing is removed.
    Ended,
}

/// Whether the snapshot grants `peer` exactly `restricted`.
pub(super) fn is_contact(snapshot: &RoleSnapshot, peer: &PeerId) -> bool {
    snapshot.roles.get(peer).is_some_and(Role::is_restricted)
}

impl<C: AppChannel, P: Pairing> Shared<C, P> {
    /// The only removal: `peer` must be `restricted` at the config version it is removed at.
    /// Starts from `snapshot` and reads again while that version is stale. `ended` is asked
    /// before every try.
    pub(super) async fn check_and_remove(
        &self,
        peer: &PeerId,
        mut snapshot: RoleSnapshot,
        ended: &mut (dyn FnMut() -> bool + Send),
    ) -> Result<Checked, RemoveError> {
        for attempt in 1..=MAX_CAS_ATTEMPTS {
            if !is_contact(&snapshot, peer) {
                return Ok(Checked::NotContact);
            }
            if ended() {
                return Ok(Checked::Ended);
            }
            match self.channel.remove_peer_if(peer, &snapshot.version).await {
                Ok(()) => {
                    self.lock_state().forget(peer);
                    self.report_gone(peer);
                    return Ok(Checked::Removed);
                }
                Err(RemoveError::Stale) => {}
                Err(RemoveError::NotFound) => return Ok(Checked::NotContact),
                Err(e) => return Err(e),
            }
            if attempt < MAX_CAS_ATTEMPTS {
                snapshot = self.channel.role_snapshot().await?;
            }
        }
        Ok(Checked::KeptChanging)
    }

    /// Looks at one record again. Skipped while another peer operation runs, so requests never
    /// wait behind a queue of rechecks. Leaves no retry time in the past.
    pub(super) async fn reconcile(&self, peer: &PeerId, ended: &mut (dyn FnMut() -> bool + Send)) {
        if self.lock_state().asked.contains_key(peer) {
            return self.try_again_shortly(peer);
        }
        let Ok(_ops) = self.peer_ops.try_lock() else {
            return self.try_again_shortly(peer);
        };
        let Some(record) = self.record_of(peer) else {
            self.lock_state().retry.remove(peer);
            return;
        };
        let fails = self.lock_state().retry.get(peer).map_or(0, |r| r.0);
        match self.forget_now(peer, record.cause, ended).await {
            // Ended meanwhile: not made again.
            Outcome::Failed if self.record_of(peer).is_none() => {}
            Outcome::Failed => {
                self.record_due(peer, record.cause);
                self.back_off(peer, fails.saturating_add(1));
            }
            Outcome::Deferred => {
                self.lock_state().retry.remove(peer);
            }
            // The record and its retry are gone.
            Outcome::Removed | Outcome::NotRemoved => {}
        }
    }

    fn back_off(&self, peer: &PeerId, fails: u32) {
        let mut state = self.lock_state();
        if state.pending.get(peer).is_some_and(|r| !r.is_deferred()) {
            let next = Instant::now() + retry_delay(fails);
            state.retry.insert(peer.clone(), (fails, next));
        } else {
            state.retry.remove(peer);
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
    /// need neither: held back ones are looked at, due ones once their time has come.
    pub(super) async fn look_without_events(&self) {
        let now = Instant::now();
        let peers: Vec<PeerId> = {
            let state = self.lock_state();
            let waits = |peer: &PeerId| state.retry.get(peer).is_some_and(|r| r.1 > now);
            let pending = state.pending.keys();
            pending.filter(|peer| !waits(peer)).cloned().collect()
        };
        for peer in &peers {
            self.reconcile(peer, &mut || false).await;
        }
        self.save_if_dirty();
    }

    /// A session starts: every record is to be looked at, and the delays start over.
    pub(super) fn all_records(&self) -> VecDeque<PeerId> {
        let mut state = self.lock_state();
        state.retry.clear();
        state.pending.keys().cloned().collect()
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
