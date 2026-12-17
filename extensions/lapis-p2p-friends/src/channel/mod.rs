//! The seam: what the service needs from the lapis-p2p daemon.
//!
//! Two small traits. [`Pairing`] exists in today's daemon; [`AppChannel`] (app messages) is
//! specified by `handover/p2p-app-messages.md` and not shipped yet, so the in-process `fake`
//! implements it from that text. The service is generic over both (no `dyn`).

mod codes;
mod types;

use std::future::Future;

use serde_json::Value;
use tokio::sync::mpsc::UnboundedReceiver;

pub use codes::{INVALID, NOT_AVAILABLE, NOT_CONNECTED, PAIR_WRONG_CODE, QUEUE_FULL};
pub use types::{
    ChannelError, ChannelEvent, Features, Incoming, PairError, PeerId, PeerInfo, RemoveError, Role,
    RoleSnapshot, SendError, SendMode, SendState, Sent, TopicSpec,
};

/// Peers, topics, sends and events of the daemon's app channel.
pub trait AppChannel: Send + Sync + 'static {
    /// This device's own id (the daemon's identity).
    fn local_id(&self) -> impl Future<Output = Result<PeerId, ChannelError>> + Send;

    /// The capability probe. `app_messages` false means the daemon predates app messages.
    fn features(&self) -> impl Future<Output = Result<Features, ChannelError>> + Send;

    /// Every paired peer with the role this device grants it and whether it is online.
    fn peers(&self) -> impl Future<Output = Result<Vec<PeerInfo>, ChannelError>> + Send;

    /// The role of every paired peer together with the config version they were read from.
    fn role_snapshot(&self) -> impl Future<Output = Result<RoleSnapshot, RemoveError>> + Send;

    /// Stops trusting `peer`, only if the config is still at `version`: the check and the
    /// removal are one step. Otherwise [`RemoveError::Stale`] and nothing changes. There is no
    /// removal without a version.
    fn remove_peer_if(
        &self,
        peer: &PeerId,
        version: &str,
    ) -> impl Future<Output = Result<(), RemoveError>> + Send;

    /// The ids of this device's messages still queued for `peer`, on the friends topics only
    /// (other apps of this device share the queue).
    fn queued_ids(
        &self,
        peer: &PeerId,
    ) -> impl Future<Output = Result<Vec<String>, ChannelError>> + Send;

    /// Takes the queued message `id` out of the queue. An id that is not queued (delivered,
    /// expired or cancelled meanwhile) is `Ok`.
    fn cancel_queued(&self, id: &str) -> impl Future<Output = Result<(), ChannelError>> + Send;

    /// Registers a topic for the roles in `spec` (idempotent per topic; other topics are
    /// untouched). Handover: "typed topics helpers".
    fn set_topic(&self, spec: TopicSpec) -> impl Future<Output = Result<(), ChannelError>> + Send;

    /// Removes a topic (idempotent). Senders then get an immediate nack.
    fn remove_topic(&self, topic: &str) -> impl Future<Output = Result<(), ChannelError>> + Send;

    /// Sends `data` to `peer` on `topic`. Handover: `send {peer, topic, data, queue?,
    /// ttlSeconds?, connectTimeoutSeconds?}`; every error carries a typed reason; the answer is the ack, and a missing or forbidden topic is an immediate
    /// nack ([`SendError::TopicUnavailable`]).
    fn send(
        &self,
        peer: &PeerId,
        topic: &str,
        data: Value,
        mode: SendMode,
    ) -> impl Future<Output = Result<Sent, SendError>> + Send;

    /// A stream of events: `app.message` (only for `topics`; empty means all), `app.delivered`,
    /// `app.expired`, `app.denied`, peer online state, and [`ChannelEvent::Lost`] once when the
    /// connection ends. Peer events work without app messages (the daemon predates them). A live subscription for a topic is what makes a peer a receiver: without
    /// one a send is nacked `no receiver`.
    fn subscribe(
        &self,
        topics: &[String],
    ) -> impl Future<Output = Result<UnboundedReceiver<ChannelEvent>, ChannelError>> + Send;
}

/// The invite handshake of the daemon.
pub trait Pairing: Send + Sync + 'static {
    /// Opens a single-use invite that lives `ttl_seconds` and returns its text.
    fn pair_start(
        &self,
        ttl_seconds: u64,
    ) -> impl Future<Output = Result<String, PairError>> + Send;

    /// Accepts an invite and returns the inviter's device id.
    fn pair_accept(&self, pairing: &str) -> impl Future<Output = Result<PeerId, PairError>> + Send;
}
