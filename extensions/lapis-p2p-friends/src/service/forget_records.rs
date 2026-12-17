//! The records of unfinished forgets: `State::pending`, on disk through `forget_store`.
//!
//! The file is written under the state lock, so it never goes back to an older state. A record
//! that was ended but not written stays ended in memory; the write is tried again (see
//! `events.rs` and `Service::stop`).

use std::time::Duration;

use tokio::time::Instant;

use super::forget_store::{self, SaveError, MAX_RECORDS};
use super::state::State;
use super::Shared;
use crate::channel::PeerId;

/// The delays between the tries of a due removal; the last one repeats.
pub const RETRY_BACKOFF_SECONDS: [u64; 6] = [5, 30, 60, 300, 900, 1800];

/// The delay after `fails` (at least 1) failed tries.
pub(super) fn retry_delay(fails: u32) -> Duration {
    let last = RETRY_BACKOFF_SECONDS.len() - 1;
    let index = usize::try_from(fails.saturating_sub(1)).map_or(last, |n| n.min(last));
    Duration::from_secs(RETRY_BACKOFF_SECONDS[index])
}

impl<C, P> Shared<C, P> {
    /// How many forgets of `peer` were asked in this process life.
    pub(super) fn forgets_asked(&self, peer: &PeerId) -> u64 {
        self.lock_state().forgets_asked.get(peer).map_or(0, |n| *n)
    }

    /// Makes sure a record of `peer` is kept. False when there is no room for a new one.
    fn mark_pending(&self, peer: &PeerId) -> bool {
        let (unwritten, note) = {
            let mut state = self.lock_state();
            if state.is_pending(peer) {
                return true;
            }
            if state.pending.len() >= MAX_RECORDS {
                return false;
            }
            state.pending.insert(peer.clone());
            (self.persist(&mut state), self.memory_note(&mut state))
        };
        if let Some(note) = note {
            self.log(&format!("friend.forgetPeer: {note}"));
        }
        self.note_unwritten(unwritten);
        true
    }

    /// Keeps a record of a forget that did not finish, and schedules its retry.
    pub(super) fn record_due(&self, peer: &PeerId) {
        if !self.schedule_due(peer) {
            self.log("friend.forgetPeer: too many unfinished forgets; this one is not kept");
        }
    }

    pub(super) fn schedule_due(&self, peer: &PeerId) -> bool {
        if !self.mark_pending(peer) {
            return false;
        }
        let first = (1, Instant::now() + retry_delay(1));
        self.lock_state().retry.entry(peer.clone()).or_insert(first);
        self.records_changed.notify_one();
        true
    }

    /// Ends a record (if any) without removing anything: there is nothing to remove, or the
    /// removal was just made.
    pub(super) fn drop_pending(&self, peer: &PeerId) {
        let unwritten = {
            let mut state = self.lock_state();
            if !state.pending.remove(peer) {
                return;
            }
            state.retry.remove(peer);
            self.persist(&mut state)
        };
        self.note_unwritten(unwritten);
        // A connected peer that stays (promoted) is reported by the re-read.
        self.mark_dirty();
        self.records_changed.notify_one();
    }

    /// Writes again what an earlier write did not.
    pub(super) fn save_if_dirty(&self) {
        let mut state = self.lock_state();
        if state.store_dirty {
            // Logged when it failed first.
            let _ = self.write(&mut state);
        }
    }

    fn write(&self, state: &mut State) -> Result<(), SaveError> {
        if let Some(dir) = &self.deps.state_dir {
            forget_store::save(dir, &state.pending)?;
        }
        state.store_dirty = false;
        Ok(())
    }

    /// Writes a change that stands either way. True on the first failure of a streak.
    fn persist(&self, state: &mut State) -> bool {
        self.write(state).is_err() && !std::mem::replace(&mut state.store_dirty, true)
    }

    fn note_unwritten(&self, first: bool) {
        if first {
            self.log(
                "friend.forgetPeer: the unfinished forgets could not be written; trying again",
            );
            // The event loop starts its timer to write again.
            self.records_changed.notify_one();
        }
    }

    fn memory_note(&self, state: &mut State) -> Option<&'static str> {
        let first = self.deps.state_dir.is_none() && !state.memory_noted;
        state.memory_noted |= first;
        first.then_some("no data directory: a restart loses unfinished forgets")
    }
}
