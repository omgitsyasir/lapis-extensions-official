//! `friend.pairStart` and `friend.pairAccept`.

use std::sync::Arc;

use super::forget_retry::{is_contact, Checked};
use super::{Service, Shared};
use crate::channel::{AppChannel, ChannelError, PairError, Pairing, PeerId};
use crate::contract::limits::{check_ttl, MAX_PAIRING_BYTES};
use crate::contract::pair::{
    invited_peer, PairAcceptParams, PairAcceptResult, PairStartParams, PairStartResult,
};
use crate::contract::TransportId;
use crate::error::FriendsError;

impl<C: AppChannel, P: Pairing> Service<C, P> {
    pub async fn pair_start(
        &self,
        params: PairStartParams,
    ) -> Result<PairStartResult, FriendsError> {
        let ttl = check_ttl(params.ttl_seconds)?;
        let pairing = self
            .shared
            .pairing
            .pair_start(ttl)
            .await
            .map_err(pair_error)?;
        Ok(PairStartResult { pairing })
    }

    pub async fn pair_accept(
        &self,
        params: PairAcceptParams,
    ) -> Result<PairAcceptResult, FriendsError> {
        let text = params.pairing.trim();
        if text.is_empty() || text.len() > MAX_PAIRING_BYTES {
            return Err(FriendsError::bad_request(format!(
                "pairing must be 1 to {MAX_PAIRING_BYTES} bytes"
            )));
        }
        // Counted before the wait below: a block asked from here on outlives this pairing.
        let inviter = invited_peer(text).map(|peer| {
            let blocks = self.shared.blocks_asked(&peer);
            (peer, blocks)
        });
        // A `friend.forgetPeer` waits until the new peer is paired and tracked.
        let _ops = self.shared.peer_ops.lock().await;
        // A new invite of a peer whose forget is not finished lifts it: removed, then paired.
        if let Some((peer, blocks)) = inviter {
            self.shared.lift_forget(&peer, blocks).await?;
        }
        let peer = self
            .shared
            .pairing
            .pair_accept(text)
            .await
            .map_err(pair_error)?;
        // Paired again: a removal not made yet is off. A block stays and is retried.
        self.shared.drop_removal(&peer);
        Arc::clone(&self.shared).enter_scope(&peer).await;
        Ok(PairAcceptResult {
            transport: TransportId::p2p(&peer),
        })
    }
}

fn pair_error(error: PairError) -> FriendsError {
    match error {
        PairError::Rejected => FriendsError::pair_rejected("the pairing is wrong, expired or used"),
        PairError::Unavailable => {
            FriendsError::unavailable("the lapis-p2p daemon is not reachable")
        }
        // The daemon's own text may hold device names: it is neither logged nor passed on.
        PairError::Failed(_) => {
            FriendsError::pair_failed("the daemon could not complete the pairing")
        }
    }
}

impl<C: AppChannel, P: Pairing> Shared<C, P> {
    /// Before `peer` is paired again (the daemon refuses a device it still trusts): a forget
    /// that is not finished is made now, through the same check. A block asked since
    /// `blocks_before` keeps its record: it removes the new pairing too. Caller holds `peer_ops`.
    pub(super) async fn lift_forget(
        &self,
        peer: &PeerId,
        blocks_before: u64,
    ) -> Result<(), FriendsError> {
        if self.record_of(peer).is_none() {
            return Ok(());
        }
        let failed = || {
            FriendsError::unavailable("the old pairing could not be removed yet; try again shortly")
        };
        let snapshot = self.channel.role_snapshot().await.map_err(|e| {
            self.log_failure(&e);
            failed()
        })?;
        // Read again: a block may have been asked during the read.
        let block = self.is_blocked(peer) && is_contact(&snapshot, peer);
        if block {
            self.cancel_queued_for(peer).await;
        }
        match self.check_and_remove(peer, snapshot, &mut || false).await {
            Ok(Checked::KeptChanging) => {
                self.log("friend.pairAccept: nothing was removed: the config kept changing");
                Err(failed())
            }
            Ok(found) => {
                if matches!(found, Checked::Removed) {
                    self.cancel_late_block(peer, block).await;
                }
                if self.blocks_asked(peer) == blocks_before {
                    self.drop_pending(peer);
                }
                Ok(())
            }
            Err(e) => {
                self.log_failure(&e);
                Err(failed())
            }
        }
    }

    /// A new contact: it joins the peerSeen scope and its current state is reported.
    async fn enter_scope(self: Arc<Self>, peer: &PeerId) {
        let epoch = self.seen_epoch();
        let known = match self.channel.peers().await {
            Ok(peers) => peers
                .iter()
                .find(|p| &p.device_id == peer)
                .map(|p| (p.online, p.last_seen_at_ms)),
            Err(e) => {
                if matches!(e, ChannelError::Unavailable) {
                    self.peers_lost();
                }
                None
            }
        };
        self.track(peer, known, epoch);
    }
}
