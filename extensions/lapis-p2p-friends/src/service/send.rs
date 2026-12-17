//! `friend.send`: all of the transports, one result each, in request order.
//!
//! One task per unique transport, all at once. The whole request is bounded by
//! [`SEND_DEADLINE`]; a transport still pending then is `unreachable`. A send never fails for
//! network reasons: every channel error is `unreachable`. The data is the wrapper around the
//! decoded bytes; the sidecar never reads them. The request's scope picks the topic, and an
//! own-scope message is not sent to a peer that is not an own device. Nothing is sent to a
//! peer whose forget is not finished.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use tokio::task::JoinSet;
use tokio::time::{timeout_at, Instant};

use super::{Service, Shared};
use crate::channel::{AppChannel, ChannelError, Pairing, PeerInfo, SendMode};
use crate::contract::limits::{check_ttl, MAX_TRANSPORTS_PER_SEND};
use crate::contract::send::{Scope, SendParams, SendResult, TransportResult};
use crate::contract::topics::topic_for_scope;
use crate::contract::wrapper::{encode, from_base64};
use crate::contract::{TransportId, TransportState};
use crate::error::FriendsError;

/// The longest a `friend.send` may take, whatever the transports do.
pub const SEND_DEADLINE: Duration = Duration::from_secs(45);

impl<C: AppChannel, P: Pairing> Service<C, P> {
    pub async fn send(&self, params: SendParams) -> Result<SendResult, FriendsError> {
        self.shared.clone().handle_send(params).await
    }
}

/// Without a ttl a message is never queued; the sidecar never waits for a connection.
fn mode_for(ttl_seconds: Option<u64>) -> SendMode {
    match ttl_seconds {
        Some(ttl) => SendMode::queued(Some(ttl)),
        None => SendMode::direct(),
    }
    .with_connect_timeout(0)
}

impl<C: AppChannel, P: Pairing> Shared<C, P> {
    async fn handle_send(self: Arc<Self>, params: SendParams) -> Result<SendResult, FriendsError> {
        if params.transport_ids.len() > MAX_TRANSPORTS_PER_SEND {
            return Err(FriendsError::bad_request(format!(
                "at most {MAX_TRANSPORTS_PER_SEND} transports per send"
            )));
        }
        if let Some(ttl) = params.ttl_seconds {
            check_ttl(ttl)?;
        }
        params
            .transport_ids
            .iter()
            .try_for_each(TransportId::validate)?;
        let data = encode(&from_base64(&params.message)?);

        let deadline = Instant::now() + SEND_DEADLINE;
        let mut unique: Vec<TransportId> = Vec::new();
        for transport in &params.transport_ids {
            if !unique.contains(transport) {
                unique.push(transport.clone());
            }
        }
        let mode = mode_for(params.ttl_seconds);
        let done = self
            .send_all(&unique, &data, params.scope, mode, deadline)
            .await;
        let results = params
            .transport_ids
            .into_iter()
            .map(|transport| {
                let state = done
                    .get(&transport)
                    .copied()
                    .unwrap_or(TransportState::Unreachable);
                TransportResult { transport, state }
            })
            .collect();
        Ok(SendResult { results })
    }

    async fn send_all(
        self: &Arc<Self>,
        unique: &[TransportId],
        data: &Value,
        scope: Scope,
        mode: SendMode,
        deadline: Instant,
    ) -> HashMap<TransportId, TransportState> {
        let mut done = HashMap::new();
        let ready = self.lock_state().ready;
        // One look at the peers per request: the role decides who may get own content, so a
        // changed role applies at once.
        let epoch = self.seen_epoch();
        let peers: Vec<PeerInfo> = if ready {
            match timeout_at(deadline, self.channel.peers()).await {
                Ok(Ok(peers)) => peers,
                Ok(Err(ChannelError::Unavailable)) => {
                    self.peers_lost();
                    Vec::new()
                }
                _ => Vec::new(),
            }
        } else {
            Vec::new()
        };
        let topic = topic_for_scope(scope);
        let mut not_own = false;
        let mut forgetting = false;
        let mut set = JoinSet::new();
        for transport in unique {
            let Some(peer) = transport.to_peer_id() else {
                continue;
            };
            if self.lock_state().is_pending(&peer) {
                forgetting = true;
                continue;
            }
            let info = peers.iter().find(|p| p.device_id == peer);
            self.track(&peer, info.map(|p| (p.online, p.last_seen_at_ms)), epoch);
            let Some(info) = info else { continue };
            if scope == Scope::Own && !info.role.is_own() {
                not_own = true;
                continue;
            }
            let (this, transport, data) = (self.clone(), transport.clone(), data.clone());
            set.spawn(async move {
                // A forget may have started since the look above.
                if this.lock_state().is_pending(&peer) {
                    return (transport, None);
                }
                let sent = this.channel.send(&peer, topic, data, mode).await;
                (transport, Some(TransportState::from_send(&sent)))
            });
        }
        if not_own {
            self.log(
                "friend.send: an own-scope message was not sent to a peer that is not an own device",
            );
        }
        loop {
            match timeout_at(deadline, set.join_next()).await {
                // A transport without a state is answered `unreachable`.
                Ok(Some(Ok((transport, state)))) => match state {
                    Some(state) => {
                        done.insert(transport, state);
                    }
                    None => forgetting = true,
                },
                Ok(Some(Err(_))) => {}
                Ok(None) => break,
                Err(_) => {
                    self.log(
                        "friend.send: the deadline passed; pending transports are unreachable",
                    );
                    break;
                }
            }
        }
        if forgetting {
            self.log("friend.send: a message was not sent to a peer that is being forgotten");
        }
        done
    }
}
