//! The app half of the channel: gated stubs until lapis-p2p ships app messages.
//!
//! REPLACE WHEN REAL (lapis-p2p v0.2.0 A2, `contracts/p2p-v0.2.0.md`). With the capability
//! `app.messages` these become:
//!
//! - `set_topic`: `v1.app.topics.set {topic, roles}` (replaces that topic's whole entry).
//! - `remove_topic`: `v1.app.topics.remove {topic}`.
//! - `send`: `v1.app.send {peer, topic, data, queue?, ttlSeconds?, connectTimeoutSeconds?}`
//!   giving `{id, state}`; `error.code` plus `error.data.reason` map through
//!   [`SendError::from_reason`](crate::channel::SendError::from_reason).
//! - `queued_ids`: `v1.app.pending {peer}` giving the ids still queued for that peer, filtered
//!   to the topics `lapis.friends` and `lapis.friends.own`.
//! - `cancel_queued`: `v1.app.cancel {id}`; an unknown id is `Ok`.
//! - events: subscribe to `app.message`, `app.delivered`, `app.expired` and `app.denied`. The
//!   `topics` member of `v1.events.subscribe` filters `app.*` events, and it must be omitted
//!   (not sent empty) when the filter is empty.
//!
//! Until then every one of them answers [`ChannelError::Missing`] (no feature) or
//! [`ChannelError::Unsupported`] (the daemon has it, this client cannot yet) or
//! [`SendError::Unavailable`], and never calls the daemon for app messages. The probe itself
//! is the one `v1.capabilities` call of `features.rs`.

use serde_json::Value;

use super::DaemonChannel;
use crate::channel::{AppChannel, ChannelError, PeerId, SendError, SendMode, Sent, TopicSpec};

impl DaemonChannel {
    /// Whether the daemon has app messages (probed once per connection).
    async fn has_app_messages(&self) -> Result<bool, ChannelError> {
        match self.cached_app() {
            Some(known) => Ok(known),
            None => Ok(self.features().await?.app_messages),
        }
    }

    /// What an app call answers until it is real: [`ChannelError::Missing`] for a daemon
    /// without the feature, [`ChannelError::Unsupported`] for one that has it (the daemon is
    /// fine, this client is not ready), so the status never blames the daemon wrongly.
    async fn not_yet(&self) -> ChannelError {
        match self.has_app_messages().await {
            Ok(true) => ChannelError::Unsupported,
            Ok(false) => ChannelError::Missing,
            Err(e) => e,
        }
    }

    pub(super) async fn app_set_topic(&self, _spec: TopicSpec) -> Result<(), ChannelError> {
        Err(self.not_yet().await)
    }

    pub(super) async fn app_remove_topic(&self, _topic: &str) -> Result<(), ChannelError> {
        Err(self.not_yet().await)
    }

    pub(super) async fn app_queued_ids(&self, _peer: &PeerId) -> Result<Vec<String>, ChannelError> {
        Err(self.not_yet().await)
    }

    pub(super) async fn app_cancel_queued(&self, _id: &str) -> Result<(), ChannelError> {
        Err(self.not_yet().await)
    }

    pub(super) async fn app_send(
        &self,
        _peer: &PeerId,
        _topic: &str,
        _data: Value,
        _mode: SendMode,
    ) -> Result<Sent, SendError> {
        Err(SendError::Unavailable)
    }
}
