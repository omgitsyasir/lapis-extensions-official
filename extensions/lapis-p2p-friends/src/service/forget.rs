//! `friend.forgetPeer`: stop trusting a friend's device.
//!
//! Only a peer whose role is exactly `restricted` is removed, at once; the daemon checks the
//! role and removes in one step, and there is no removal without that check. What is still
//! queued for the peer goes with it. The removal is local: the other side still trusts this
//! device. `cause` is checked and otherwise unused.
//!
//! A request is recorded (`forget_records.rs`) the moment it is read, before `$/cancel`,
//! `shutdown`, a full queue or a wait can drop it, so nothing depends on core asking again.
//! The record goes when the peer is removed or turns out not to be `restricted`; until then
//! `forget_retry.rs` tries again through the same flow, `Shared::forget_now`. While a record
//! exists nothing is sent to the peer and nothing from it reaches core.

use std::future::Future;
use std::sync::Arc;

use super::{Service, Shared};
use crate::channel::{AppChannel, Pairing, PeerId, RemoveError};
use crate::contract::forget::{ForgetPeerParams, ForgetPeerResult};
use crate::error::FriendsError;

const REMOVED: ForgetPeerResult = ForgetPeerResult { removed: true };
const NOT_REMOVED: ForgetPeerResult = ForgetPeerResult { removed: false };

/// What one try to forget a peer came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Outcome {
    Removed,
    /// There is nothing to remove.
    NotRemoved,
    /// The peer may still be trusted: the caller keeps the record.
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
            peer.map(|peer| Asked::record(self.shared.clone(), peer))
        });
        async move {
            match asked? {
                Some(asked) => asked.shared.request_forget(&asked.peer).await,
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
}

impl<C, P> Asked<C, P> {
    fn record(shared: Arc<Shared<C, P>>, peer: PeerId) -> Self {
        {
            let mut state = shared.lock_state();
            *state.asked.entry(peer.clone()).or_default() += 1;
            *state.forgets_asked.entry(peer.clone()).or_default() += 1;
        }
        shared.record_due(&peer);
        Self { shared, peer }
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
    async fn request_forget(&self, peer: &PeerId) -> Result<ForgetPeerResult, FriendsError> {
        let _ops = self.peer_ops.lock().await;
        match self.forget_now(peer, None).await {
            Outcome::Removed => Ok(REMOVED),
            Outcome::NotRemoved => Ok(NOT_REMOVED),
            Outcome::Failed => {
                // The delays start from this answer.
                self.lock_state().retry.remove(peer);
                self.record_due(peer);
                Err(FriendsError::unavailable(
                    "not removed yet; the sidecar keeps retrying",
                ))
            }
        }
    }

    /// Removes `peer` if it is `restricted` and ends its record, unless a forget was read since
    /// `forgets_before` was counted: that one keeps the record. The caller holds `peer_ops`.
    pub(super) async fn forget_now(&self, peer: &PeerId, forgets_before: Option<u64>) -> Outcome {
        // Again: an earlier removal may have ended the record since this request was read.
        // Without room the removal goes on unrecorded.
        let _ = self.schedule_due(peer);
        let outcome = match self.channel.remove_restricted_peer(peer).await {
            Ok(()) => {
                self.lock_state().forget(peer);
                self.report_gone(peer);
                Outcome::Removed
            }
            Err(RemoveError::NotFound | RemoveError::NotRestricted) => Outcome::NotRemoved,
            Err(e) => {
                self.log_failure(&e);
                return Outcome::Failed;
            }
        };
        // After the removal: a crash in between leaves a record that the next look drops.
        if forgets_before.is_none_or(|before| before == self.forgets_asked(peer)) {
            self.drop_pending(peer);
        }
        outcome
    }

    fn log_failure(&self, error: &RemoveError) {
        match error {
            RemoveError::Unsupported => self
                .log("friend.forgetPeer: nothing was removed: lapis-p2p v0.2.0 or later is needed"),
            e => self.log(&format!("friend.forgetPeer: nothing was removed: {e}")),
        }
    }
}
