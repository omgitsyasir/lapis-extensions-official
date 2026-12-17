//! `friend.forgetPeer`: stop trusting a friend's device.
//!
//! Only a peer whose role is exactly `restricted` is removed. The role is read with the
//! daemon's config version and the removal is made only at that version, so a peer whose role
//! changed meanwhile is never removed; there is no removal without that check. The removal is
//! local: the other side still trusts this device.
//!
//! `cause: remove` waits for the messages of this device still queued for the peer; `block`
//! (also no cause) cancels them and removes at once, and is never held back.
//!
//! A request is recorded (`forget_records.rs`) the moment it is read, before `$/cancel`,
//! `shutdown`, a full queue or a wait can drop it, so nothing depends on core asking again.
//! The record goes when the peer is removed or turns out not to be `restricted`. Until then it
//! is held back (messages of this device are still queued for the peer) or due, and
//! `forget_retry.rs` looks at it again through the same flow, `Shared::forget_now`. While a record exists nothing is sent to the
//! peer and nothing from it reaches core.

use std::collections::BTreeSet;
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use super::forget_records::Hold;
use super::forget_retry::{is_contact, Checked};
use super::{Service, Shared};
use crate::channel::{AppChannel, ChannelError, Pairing, PeerId, RemoveError};
use crate::contract::forget::{Cause, ForgetPeerParams, ForgetPeerResult};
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

/// What one try to forget a peer came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Outcome {
    Removed,
    /// There is nothing to remove; any record is gone.
    NotRemoved,
    Deferred,
    /// The peer may still be trusted: the caller keeps a record.
    Failed,
}

impl<C: AppChannel, P: Pairing> Service<C, P> {
    /// The forget is recorded by this call itself, not when the future first runs: dropping the
    /// future loses nothing. Needs the daemon only, not app messages or a started session.
    pub fn forget_peer(
        &self,
        params: ForgetPeerParams,
    ) -> impl Future<Output = Result<ForgetPeerResult, FriendsError>> + Send + 'static {
        let asked = params.transport.validate().map(|()| {
            let peer = params.transport.to_peer_id();
            peer.map(|peer| Asked::record(self.shared.clone(), peer, params.cause))
        });
        async move {
            match asked? {
                Some(asked) => {
                    let Asked {
                        shared,
                        peer,
                        cause,
                    } = &asked;
                    shared.request_forget(peer, *cause).await
                }
                None => Ok(NOT_REMOVED),
            }
        }
    }
}

/// A request that was read and is not yet answered or dropped. While it lives the record of its
/// peer is its own and no retry takes it; after that the record, if still there, is retried.
struct Asked<C, P> {
    shared: Arc<Shared<C, P>>,
    peer: PeerId,
    cause: Cause,
}

impl<C, P> Asked<C, P> {
    fn record(shared: Arc<Shared<C, P>>, peer: PeerId, cause: Cause) -> Self {
        *shared.lock_state().asked.entry(peer.clone()).or_default() += 1;
        if cause == Cause::Block {
            let mut state = shared.lock_state();
            *state.blocks_asked.entry(peer.clone()).or_default() += 1;
        }
        shared.record_due(&peer, cause);
        Self {
            shared,
            peer,
            cause,
        }
    }
}

impl<C, P> Drop for Asked<C, P> {
    fn drop(&mut self) {
        {
            let mut state = self.shared.lock_state();
            if let Some(count) = state.asked.get_mut(&self.peer) {
                *count -= 1;
                if *count == 0 {
                    state.asked.remove(&self.peer);
                }
            }
        }
        self.shared.records_changed.notify_one();
    }
}

impl<C: AppChannel, P: Pairing> Shared<C, P> {
    /// One peer operation at a time.
    async fn request_forget(
        &self,
        peer: &PeerId,
        asked: Cause,
    ) -> Result<ForgetPeerResult, FriendsError> {
        let _ops = self.peer_ops.lock().await;
        // A block outranks a removal: a later removal does not weaken it.
        let cause = match self.record_of(peer) {
            Some(record) if record.cause == Cause::Block => Cause::Block,
            _ => asked,
        };
        match self.forget_now(peer, cause, &mut || false).await {
            Outcome::Removed => Ok(REMOVED),
            Outcome::NotRemoved => Ok(NOT_REMOVED),
            Outcome::Deferred => Ok(HELD_BACK),
            Outcome::Failed => {
                // The delays start from this answer.
                self.lock_state().retry.remove(peer);
                self.record_due(peer, cause);
                Err(FriendsError::unavailable(
                    "not removed yet; the sidecar keeps retrying",
                ))
            }
        }
    }

    /// Check, then remove or hold back. The caller holds `peer_ops`. `ended` says whether the
    /// record this run works for is gone (paired again); it is asked before every step that
    /// changes something.
    pub(super) async fn forget_now(
        &self,
        peer: &PeerId,
        cause: Cause,
        ended: &mut (dyn FnMut() -> bool + Send),
    ) -> Outcome {
        match self.channel.local_id().await {
            Ok(own) if &own == peer => return self.nothing_to_remove(peer),
            Ok(_) => {}
            Err(e) => return self.read_failed(&e),
        }
        let snapshot = match self.channel.role_snapshot().await {
            Ok(snapshot) => snapshot,
            Err(e) => {
                self.log_failure(&e);
                return Outcome::Failed;
            }
        };
        if !is_contact(&snapshot, peer) {
            return self.nothing_to_remove(peer);
        }
        if ended() {
            return Outcome::NotRemoved;
        }
        let mut block = cause == Cause::Block;
        if !block {
            let queued = match self.queued_for(peer).await {
                Ok(queued) => queued,
                Err(e) => return self.read_failed(&e),
            };
            match self.record_of(peer) {
                // Messages queued since the first time do not count.
                Some(record) if record.is_deferred() => {
                    if !record.wait_for.is_disjoint(&queued) {
                        return Outcome::Deferred;
                    }
                }
                _ => {
                    if ended() {
                        return Outcome::NotRemoved;
                    }
                    if !queued.is_empty() {
                        match self.defer(peer, queued) {
                            Hold::Kept => return Outcome::Deferred,
                            // Asked while this removal ran: it goes on as a block.
                            Hold::Blocked => block = true,
                            Hold::Refused => {}
                        }
                    }
                }
            }
        }
        if block {
            // Recorded first: nothing goes to or comes from the peer from here on, and a
            // request that is dropped half way is retried.
            self.hold_off(peer);
            self.cancel_queued_for(peer).await;
        }
        match self.check_and_remove(peer, snapshot, ended).await {
            Ok(Checked::Ended) => return Outcome::NotRemoved,
            Ok(Checked::Removed) => {
                // After the removal: a crash in between leaves a record that the next look
                // drops.
                self.cancel_late_block(peer, block).await;
                self.drop_pending(peer);
                return Outcome::Removed;
            }
            Ok(Checked::NotContact) => return self.nothing_to_remove(peer),
            Ok(Checked::KeptChanging) => {
                self.log("friend.forgetPeer: nothing was removed: the config kept changing");
            }
            Err(e) => self.log_failure(&e),
        }
        self.end_wait(peer);
        Outcome::Failed
    }

    /// After a removal: a block asked while it ran still cancels.
    pub(super) async fn cancel_late_block(&self, peer: &PeerId, cancelled: bool) {
        if !cancelled && self.is_blocked(peer) {
            self.cancel_queued_for(peer).await;
        }
    }

    fn nothing_to_remove(&self, peer: &PeerId) -> Outcome {
        self.drop_pending(peer);
        Outcome::NotRemoved
    }

    fn read_failed(&self, error: &ChannelError) -> Outcome {
        self.log(&format!("friend.forgetPeer: nothing was removed: {error}"));
        Outcome::Failed
    }

    pub(super) fn log_failure(&self, error: &RemoveError) {
        match error {
            RemoveError::Unsupported => self
                .log("friend.forgetPeer: nothing was removed: lapis-p2p v0.2.0 or later is needed"),
            e => self.log(&format!("friend.forgetPeer: nothing was removed: {e}")),
        }
    }

    /// Cancels what is queued for `peer`. A failure never stops the removal: a removed peer
    /// gets no connection, and a retry cancels again.
    pub(super) async fn cancel_queued_for(&self, peer: &PeerId) {
        let queued = match self.queued_for(peer).await {
            Ok(queued) => queued,
            Err(e) => return self.log_not_cancelled(&e),
        };
        let mut failed = None;
        for id in &queued {
            if let Err(e) = self.channel.cancel_queued(id).await {
                failed = Some(e);
            }
        }
        if let Some(e) = failed {
            self.log_not_cancelled(&e);
        }
    }

    fn log_not_cancelled(&self, error: &ChannelError) {
        self.log(&format!(
            "friend.forgetPeer: queued messages could not be cancelled: {error}"
        ));
    }

    /// The messages queued for `peer`; none without app messages (nothing was queued by us).
    async fn queued_for(&self, peer: &PeerId) -> Result<BTreeSet<String>, ChannelError> {
        match self.channel.queued_ids(peer).await {
            Ok(ids) => Ok(ids.into_iter().collect()),
            Err(ChannelError::Missing | ChannelError::Unsupported) => Ok(BTreeSet::new()),
            Err(e) => Err(e),
        }
    }
}
