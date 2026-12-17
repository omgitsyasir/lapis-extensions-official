//! The receive path: one app message becomes `friend.received`, or is dropped.
//!
//! Drops are logged without content (a reason only). The sidecar never reads the envelope.

use super::{Notification, Shared};
use crate::channel::{AppChannel, Incoming, Pairing};
use crate::contract::notify::ReceivedParams;
use crate::contract::topics::{TOPIC_FRIENDS, TOPIC_OWN};
use crate::contract::wrapper::{decode, to_base64};
use crate::contract::TransportId;

impl<C: AppChannel, P: Pairing> Shared<C, P> {
    pub(super) async fn on_message(&self, incoming: Incoming) {
        if incoming.topic != TOPIC_FRIENDS && incoming.topic != TOPIC_OWN {
            self.log("dropped a message on a topic this sidecar does not serve");
            return;
        }
        let Ok(bytes) = decode(&incoming.data) else {
            self.log("dropped a message whose data is not the wrapper or is over the size cap");
            return;
        };
        if incoming.topic == TOPIC_OWN && !self.sender_is_own(&incoming).await {
            self.log("dropped an own-device message from a peer that is not an own device");
            return;
        }
        // Last, so that a forget that started meanwhile counts.
        if self.lock_state().is_pending(&incoming.device_id) {
            self.log("dropped a message from a peer that is being forgotten");
            return;
        }
        self.emit(Notification::Received(ReceivedParams {
            transport: TransportId::p2p(&incoming.device_id),
            message: to_base64(&bytes),
        }));
        // A peer that just wrote to us is online.
        self.track(&incoming.device_id, Some((true, None)));
    }

    /// The own topic is for the user's own devices: the sender must hold role `full` or
    /// `admin` now (defence in depth, the daemon already filters by role).
    async fn sender_is_own(&self, incoming: &Incoming) -> bool {
        match self.channel.peers().await {
            Ok(peers) => peers
                .iter()
                .any(|p| p.device_id == incoming.device_id && p.role.is_own()),
            Err(_) => false,
        }
    }
}
