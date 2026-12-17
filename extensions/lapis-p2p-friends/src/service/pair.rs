//! `friend.pairStart` and `friend.pairAccept`.

use std::sync::Arc;

use super::{Service, Shared};
use crate::channel::{AppChannel, PairError, Pairing};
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
        // A `friend.forgetPeer` waits until the new peer is paired and tracked.
        let _ops = self.shared.peer_ops.lock().await;
        // A new invite of a peer whose forget is not finished lifts it: removed, then paired.
        if let Some(peer) = invited_peer(text) {
            self.shared.lift_forget(&peer).await?;
        }
        let peer = self
            .shared
            .pairing
            .pair_accept(text)
            .await
            .map_err(pair_error)?;
        // Paired again: a removal not made yet is off.
        self.shared.drop_pending(&peer);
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
    /// A new contact: it joins the peerSeen scope and its current state is reported.
    async fn enter_scope(self: Arc<Self>, peer: &crate::channel::PeerId) {
        let known = match self.channel.peers().await {
            Ok(peers) => peers
                .iter()
                .find(|p| &p.device_id == peer)
                .map(|p| (p.online, p.last_seen_at_ms)),
            Err(_) => None,
        };
        self.track(peer, known);
    }
}
