//! The records of unfinished forgets: `State::pending`, on disk through `forget_store`.
//!
//! The file is written under the state lock, so it never goes back to an older state. A record
//! that was ended but not written stays ended in memory; the write is tried again (see
//! `events.rs` and `Service::stop`).

use std::collections::BTreeSet;
use std::time::Duration;

use tokio::time::Instant;

use super::forget_store::{self, Record, SaveError, MAX_RECORDS};
use super::state::State;
use super::{Shared, MAX_WAIT_IDS};
use crate::channel::PeerId;
use crate::contract::forget::Cause;

/// The delays between the tries of a due removal; the last one repeats.
pub const RETRY_BACKOFF_SECONDS: [u64; 6] = [5, 30, 60, 300, 900, 1800];

/// What became of a removal that was to be held back.
pub(super) enum Hold {
    Kept,
    /// It cannot be kept: remove now.
    Refused,
    /// A block is recorded: nothing is held back.
    Blocked,
}

/// The delay after `fails` (at least 1) failed tries.
pub(super) fn retry_delay(fails: u32) -> Duration {
    let last = RETRY_BACKOFF_SECONDS.len() - 1;
    let index = usize::try_from(fails.saturating_sub(1)).map_or(last, |n| n.min(last));
    Duration::from_secs(RETRY_BACKOFF_SECONDS[index])
}

impl<C, P> Shared<C, P> {
    pub(super) fn record_of(&self, peer: &PeerId) -> Option<Record> {
        self.lock_state().pending.get(peer).cloned()
    }

    /// How many blocks of `peer` were asked in this process life.
    pub(super) fn blocks_asked(&self, peer: &PeerId) -> u64 {
        self.lock_state().blocks_asked.get(peer).map_or(0, |n| *n)
    }

    pub(super) fn is_blocked(&self, peer: &PeerId) -> bool {
        let state = self.lock_state();
        let record = state.pending.get(peer);
        record.is_some_and(|r| r.cause == Cause::Block)
    }

    /// Records a held back removal, on disk first when there is a data directory. Refused when
    /// it cannot be kept (over a limit, or not written): the caller then removes now, because
    /// a lost record would leave the peer trusted. It never replaces a block.
    pub(super) fn defer(&self, peer: &PeerId, wait_for: BTreeSet<String>) -> Hold {
        let (kept, note) = {
            let mut state = self.lock_state();
            if state
                .pending
                .get(peer)
                .is_some_and(|r| r.cause == Cause::Block)
            {
                return Hold::Blocked;
            }
            let held = state.pending.values().filter(|r| r.is_deferred()).count();
            let full = !state.is_pending(peer) && state.pending.len() >= MAX_RECORDS;
            if wait_for.len() > MAX_WAIT_IDS || held >= self.deps.max_deferred || full {
                (false, Some("too many to hold back; removing now"))
            } else {
                let record = Record {
                    cause: Cause::Remove,
                    wait_for,
                };
                let before = state.pending.insert(peer.clone(), record);
                if self.write(&mut state).is_err() {
                    // Back to what the file says, so that ending it later is written there.
                    match before {
                        Some(before) => state.pending.insert(peer.clone(), before),
                        None => state.pending.remove(peer),
                    };
                    (false, Some("the record was not written; removing now"))
                } else {
                    state.retry.remove(peer);
                    (true, self.memory_note(&mut state))
                }
            }
        };
        if let Some(note) = note {
            self.log(&format!("friend.forgetPeer: {note}"));
        }
        if kept {
            // The event loop starts its recheck timer.
            self.records_changed.notify_one();
            Hold::Kept
        } else {
            Hold::Refused
        }
    }

    /// Makes sure a record of `peer` is kept. One that is there keeps what it waits for,
    /// except that a block never waits. False when there is no room for a new one.
    fn mark_pending(&self, peer: &PeerId, cause: Cause) -> bool {
        let (unwritten, note) = {
            let mut state = self.lock_state();
            let full = state.pending.len() >= MAX_RECORDS;
            match state.pending.get_mut(peer) {
                Some(record) if cause == Cause::Block && record.cause != Cause::Block => {
                    *record = Record::due(cause);
                }
                Some(_) => return true,
                None if full => return false,
                None => {
                    state.pending.insert(peer.clone(), Record::due(cause));
                }
            }
            (self.persist(&mut state), self.memory_note(&mut state))
        };
        if let Some(note) = note {
            self.log(&format!("friend.forgetPeer: {note}"));
        }
        self.note_unwritten(unwritten);
        true
    }

    /// Keeps a record of a forget that did not finish, and schedules its retry.
    pub(super) fn record_due(&self, peer: &PeerId, cause: Cause) {
        if !self.schedule_due(peer, cause) {
            self.log("friend.forgetPeer: too many unfinished forgets; this one is not kept");
        }
    }

    /// The start of a block: the record (made again if something ended it since the request was
    /// read) is there before the first cancel, and the peer leaves the `peerSeen` scope.
    /// Without room the block goes on unrecorded.
    pub(super) fn hold_off(&self, peer: &PeerId) {
        self.schedule_due(peer, Cause::Block);
        self.lock_state().forget(peer);
    }

    fn schedule_due(&self, peer: &PeerId, cause: Cause) -> bool {
        if !self.mark_pending(peer, cause) {
            return false;
        }
        {
            let mut state = self.lock_state();
            if state.pending.get(peer).is_some_and(|r| !r.is_deferred()) {
                let first = (1, Instant::now() + retry_delay(1));
                state.retry.entry(peer.clone()).or_insert(first);
            }
        }
        self.records_changed.notify_one();
        true
    }

    /// A removal that was tried and failed waits for no message any more: it is due.
    pub(super) fn end_wait(&self, peer: &PeerId) {
        let unwritten = {
            let mut state = self.lock_state();
            match state.pending.get_mut(peer) {
                Some(record) if record.is_deferred() => record.wait_for.clear(),
                _ => return,
            }
            self.persist(&mut state)
        };
        self.note_unwritten(unwritten);
    }

    /// Ends a record (if any) without removing anything: there is nothing to remove, or the
    /// removal was just made.
    pub(super) fn drop_pending(&self, peer: &PeerId) {
        self.end_record(peer, |_| true);
    }

    /// A new pairing ends a removal that is not made yet, never a block.
    pub(super) fn drop_removal(&self, peer: &PeerId) {
        self.end_record(peer, |record| record.cause != Cause::Block);
    }

    fn end_record(&self, peer: &PeerId, ends: fn(&Record) -> bool) {
        let unwritten = {
            let mut state = self.lock_state();
            if !state.pending.get(peer).is_some_and(ends) {
                return;
            }
            state.retry.remove(peer);
            state.pending.remove(peer);
            self.persist(&mut state)
        };
        self.note_unwritten(unwritten);
        // A connected peer that stays (promoted, paired again) is reported by the re-read.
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
            self.log("friend.forgetPeer: the held back forgets could not be written; trying again");
            // The event loop starts its recheck timer.
            self.records_changed.notify_one();
        }
    }

    fn memory_note(&self, state: &mut State) -> Option<&'static str> {
        let first = self.deps.state_dir.is_none() && !state.memory_noted;
        state.memory_noted |= first;
        first.then_some("no data directory: a restart loses what is held back")
    }
}
