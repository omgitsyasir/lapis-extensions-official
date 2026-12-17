//! The receive path: one app message becomes `friend.received`, or is dropped.
//!
//! Drops are logged without content (a reason only). The sidecar never reads the envelope.

use super::{Notification, Shared};
use crate::channel::{AppChannel, Incoming, Pairing};
use crate::contract::notify::ReceivedParams;
use crate::contract::topics::TOPIC_FRIENDS;
use crate::contract::wrapper::{decode, to_base64};
use crate::contract::TransportId;

impl<C: AppChannel, P: Pairing> Shared<C, P> {
    pub(super) fn on_message(&self, incoming: Incoming) {
        if incoming.topic != TOPIC_FRIENDS {
            self.log("dropped a message on a topic this sidecar does not serve");
            return;
        }
        let Ok(bytes) = decode(&incoming.data) else {
            self.log("dropped a message whose data is not the wrapper or is over the size cap");
            return;
        };
        // Last, so that a forget that started meanwhile counts.
        if self.lock_state().is_pending(&incoming.device_id) {
            self.log("dropped a message from a peer that is being forgotten");
            return;
        }
        self.emit(Notification::Received(ReceivedParams {
            transport: TransportId::p2p(&incoming.device_id),
            message: to_base64(&bytes),
        }));
        self.track_sender(&incoming.device_id);
    }
}
