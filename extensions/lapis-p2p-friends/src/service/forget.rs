//! `friend.forgetPeer`: stop trusting a friend's device.
//!
//! Only a peer whose role is exactly `restricted` is removed. The role is read with the
//! daemon's config version and the removal is made only at that version, so a peer whose role
//! changed meanwhile is never removed; there is no removal without that check. The removal is
//! local: the other side still trusts this device.
//!
//! While messages of this device are still queued for the peer the removal is held back (a
//! record in `State::deferred`, on disk through `forget_store`): [`Shared::reconcile`] makes it,
//! through the same check, once none of the messages that were queued at the time of the request
//! is pending. A peer that is no longer `restricted`, or is paired again, loses its record.

use std::collections::BTreeSet;
use std::time::Duration;

use super::{forget_store, Service, Shared};
use crate::channel::{AppChannel, ChannelError, Pairing, PeerId, RemoveError, Role, RoleSnapshot};
use crate::contract::forget::{ForgetPeerParams, ForgetPeerResult};
use crate::error::FriendsError;

/// How often a removal that found the config changed is tried, the first try included.
pub const MAX_CAS_ATTEMPTS: u32 = 3;
/// The most messages one held back removal waits for; with more, the peer is removed at once.
pub const MAX_WAIT_IDS: usize = 256;
/// How often the held back removals are looked at again without an event.
pub const RECHECK_EVERY: Duration = Duration::from_secs(60);

const REMOVED: ForgetPeerResult = ForgetPeerResult {
    removed: true,
    deferred: false,
};
const NOT_REMOVED: ForgetPeerResult = ForgetPeerResult {
    removed: false,
    deferred: false,
};
const HELD_BACK: ForgetPeerResult = ForgetPeerResult {
    removed: false,
    deferred: true,
};

impl<C: AppChannel, P: Pairing> Service<C, P> {
    /// Needs the daemon only, not app messages or a started session.
    pub async fn forget_peer(
        &self,
        params: ForgetPeerParams,
    ) -> Result<ForgetPeerResult, FriendsError> {
        params.transport.validate()?;
        match params.transport.to_peer_id() {
            Some(peer) => self.shared.forget_contact(&peer).await,
            None => Ok(NOT_REMOVED),
        }
    }
}

impl<C: AppChannel, P: Pairing> Shared<C, P> {
    /// Check, then remove or hold back, one caller at a time.
    async fn forget_contact(&self, peer: &PeerId) -> Result<ForgetPeerResult, FriendsError> {
        let _ops = self.peer_ops.lock().await;
        match self.channel.local_id().await {
            Ok(own) if &own == peer => return Ok(NOT_REMOVED),
            Ok(_) => {}
            Err(ChannelError::Unavailable) => return Err(unreachable_daemon()),
            Err(e) => {
                self.log(&format!("friend.forgetPeer: nothing was removed: {e}"));
                return Ok(NOT_REMOVED);
            }
        }
        let snapshot = match self.channel.role_snapshot().await {
            Ok(snapshot) => snapshot,
            Err(e) => return self.not_removed(&e),
        };
        if !is_contact(&snapshot, peer) {
            self.drop_deferred(peer);
            return Ok(NOT_REMOVED);
        }
        let queued = self.queued_for(peer).await.map_err(|e| {
            self.log(&format!("friend.forgetPeer: nothing was removed: {e}"));
            FriendsError::unavailable("the queued messages could not be read")
        })?;
        match self.waits_for(peer) {
            // Asked again: messages queued since the first time do not count.
            Some(wait_for) if !wait_for.is_disjoint(&queued) => return Ok(HELD_BACK),
            Some(_) => {}
            None if !queued.is_empty() && self.defer(peer, queued) => return Ok(HELD_BACK),
            None => {}
        }
        match self.check_and_remove(peer, snapshot).await {
            Ok(true) => Ok(REMOVED),
            Ok(false) => Ok(NOT_REMOVED),
            Err(e) => self.not_removed(&e),
        }
    }

    /// Looks at a held back removal again. Skipped while another peer operation runs: a
    /// later event or the next recheck tries again, so requests never wait behind a queue of
    /// rechecks.
    pub(super) async fn reconcile(&self, peer: &PeerId) {
        let Ok(_ops) = self.peer_ops.try_lock() else {
            return;
        };
        let Some(wait_for) = self.waits_for(peer) else {
            return;
        };
        match self.channel.local_id().await {
            Ok(own) if &own == peer => return self.drop_deferred(peer),
            Ok(_) => {}
            Err(_) => return,
        }
        let Ok(queued) = self.queued_for(peer).await else {
            return;
        };
        let snapshot = match self.channel.role_snapshot().await {
            Ok(snapshot) => snapshot,
            Err(e) => {
                let _ = self.not_removed(&e);
                return;
            }
        };
        if !is_contact(&snapshot, peer) {
            return self.drop_deferred(peer);
        }
        if !wait_for.is_disjoint(&queued) {
            return;
        }
        if let Err(e) = self.check_and_remove(peer, snapshot).await {
            let _ = self.not_removed(&e);
        }
    }

    /// The only removal: `peer` must be `restricted` at the config version it is removed at.
    /// Starts from `snapshot` and reads again while that version is stale. Whether it removed.
    async fn check_and_remove(
        &self,
        peer: &PeerId,
        mut snapshot: RoleSnapshot,
    ) -> Result<bool, RemoveError> {
        for attempt in 1..=MAX_CAS_ATTEMPTS {
            if !is_contact(&snapshot, peer) {
                self.drop_deferred(peer);
                return Ok(false);
            }
            match self.channel.remove_peer_if(peer, &snapshot.version).await {
                Ok(()) => {
                    self.lock_state().forget(peer);
                    // After the removal: a crash in between leaves a record that the next
                    // look drops.
                    self.drop_deferred(peer);
                    return Ok(true);
                }
                Err(RemoveError::Stale) => {}
                Err(RemoveError::NotFound) => {
                    self.drop_deferred(peer);
                    return Ok(false);
                }
                Err(e) => return Err(e),
            }
            if attempt < MAX_CAS_ATTEMPTS {
                snapshot = self.channel.role_snapshot().await?;
            }
        }
        self.log("friend.forgetPeer: nothing was removed: the config kept changing");
        Ok(false)
    }

    /// The messages queued for `peer`; none without app messages (nothing was queued by us).
    async fn queued_for(&self, peer: &PeerId) -> Result<BTreeSet<String>, ChannelError> {
        match self.channel.queued_ids(peer).await {
            Ok(ids) => Ok(ids.into_iter().collect()),
            Err(ChannelError::Missing | ChannelError::Unsupported) => Ok(BTreeSet::new()),
            Err(e) => Err(e),
        }
    }

    fn waits_for(&self, peer: &PeerId) -> Option<BTreeSet<String>> {
        self.lock_state().deferred.get(peer).cloned()
    }

    /// Records the held back removal, on disk first when there is a data directory. False
    /// when it cannot be kept (over a limit, or not written): the caller then removes now,
    /// because a lost record would leave the peer trusted.
    fn defer(&self, peer: &PeerId, wait_for: BTreeSet<String>) -> bool {
        let (kept, note) = {
            let mut state = self.lock_state();
            if wait_for.len() > MAX_WAIT_IDS || state.deferred.len() >= self.deps.max_deferred {
                (false, Some("too many to hold back; removing now"))
            } else {
                state.deferred.insert(peer.clone(), wait_for);
                match &self.deps.state_dir {
                    Some(dir) if forget_store::save(dir, &state.deferred).is_err() => {
                        state.deferred.remove(peer);
                        (false, Some("the record was not written; removing now"))
                    }
                    Some(_) => (true, None),
                    None => {
                        let first = !std::mem::replace(&mut state.memory_noted, true);
                        let note = "no data directory: a restart loses what is held back";
                        (true, first.then_some(note))
                    }
                }
            }
        };
        if let Some(note) = note {
            self.log(&format!("friend.forgetPeer: {note}"));
        }
        if kept {
            // The event loop starts its recheck timer.
            self.deferred_added.notify_one();
        }
        kept
    }

    /// Ends a held back removal (if any) without removing anything.
    pub(super) fn drop_deferred(&self, peer: &PeerId) {
        let failed = {
            let mut state = self.lock_state();
            if state.deferred.remove(peer).is_none() {
                return;
            }
            // Written under the state lock, so the file never goes back to an older state.
            let dir = self.deps.state_dir.as_ref();
            dir.is_some_and(|dir| forget_store::save(dir, &state.deferred).is_err())
        };
        if failed {
            self.log("friend.forgetPeer: the held back forgets could not be written");
        }
    }

    fn not_removed(&self, error: &RemoveError) -> Result<ForgetPeerResult, FriendsError> {
        match error {
            RemoveError::Unavailable => return Err(unreachable_daemon()),
            RemoveError::NotFound => {}
            RemoveError::Unsupported => self
                .log("friend.forgetPeer: nothing was removed: lapis-p2p v0.2.0 or later is needed"),
            e => self.log(&format!("friend.forgetPeer: nothing was removed: {e}")),
        }
        Ok(NOT_REMOVED)
    }
}

/// Whether the snapshot grants `peer` exactly `restricted`.
fn is_contact(snapshot: &RoleSnapshot, peer: &PeerId) -> bool {
    snapshot.roles.get(peer).is_some_and(Role::is_restricted)
}

fn unreachable_daemon() -> FriendsError {
    FriendsError::unavailable("the lapis-p2p daemon is not reachable")
}
