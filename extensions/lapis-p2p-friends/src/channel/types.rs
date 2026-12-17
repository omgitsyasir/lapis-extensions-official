//! The value types of the seam (decision D3).

use std::collections::BTreeMap;

use lapis_p2p::group::ids::valid_device_id;
use serde_json::Value;

/// A lapis-p2p device id: 1 to 80 of `A-Z`, `0-9` and `-`, not starting or ending in `-`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PeerId(String);

impl PeerId {
    pub fn parse(text: &str) -> Option<Self> {
        valid_device_id(text).then(|| Self(text.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for PeerId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// The role a device grants a peer (`restricted`, `full`, `admin`, or one this crate does not
/// know).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Role(String);

impl Role {
    pub fn new(name: impl Into<String>) -> Self {
        Self(name.into())
    }

    pub fn restricted() -> Self {
        Self::new("restricted")
    }

    pub fn full() -> Self {
        Self::new("full")
    }

    pub fn admin() -> Self {
        Self::new("admin")
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Exactly `restricted`: a contact, and the only role `friend.forgetPeer` may remove.
    pub fn is_restricted(&self) -> bool {
        self.0 == "restricted"
    }

    /// `full` and `admin` peers are the user's own devices.
    pub fn is_own(&self) -> bool {
        matches!(self.0.as_str(), "full" | "admin")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerInfo {
    pub device_id: PeerId,
    pub name: String,
    pub role: Role,
    pub online: bool,
    /// Absent until the daemon reports last-seen times.
    pub last_seen_at_ms: Option<u64>,
    /// The wire features the peer announced in its hello (v0.2.0 A1); empty while it is
    /// disconnected or for a v0.1.0 peer.
    pub features: Vec<String>,
}

/// The roles this device grants, with the version of the daemon config they were read from
/// (one snapshot).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoleSnapshot {
    pub version: String,
    pub roles: BTreeMap<PeerId, Role>,
}

/// Why a role snapshot was not read or a peer not removed. Nothing was removed (but a removal
/// that ends `Unavailable` may have reached the daemon).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RemoveError {
    /// The config changed since the given version.
    #[error("the config changed")]
    Stale,
    #[error("no such peer")]
    NotFound,
    /// The daemon has no config versions (before v0.2.0), so it cannot check and remove in
    /// one step.
    #[error("the daemon has no config versions")]
    Unsupported,
    #[error("daemon unavailable")]
    Unavailable,
    /// The daemon's text may hold device names: kept, never shown by `Display`.
    #[error("daemon error {code}")]
    Failed { code: i64, message: String },
}

/// A topic and the roles that may deliver to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopicSpec {
    pub topic: String,
    pub roles: Vec<Role>,
}

/// How one send behaves (`v1.app.send` `queue`, `ttlSeconds`, `connectTimeoutSeconds`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SendMode {
    /// Queue for an offline peer (or one with no receiver) instead of failing.
    pub queue: bool,
    /// Queue lifetime; `None` is the daemon default (86400 s). Ignored unless `queue`.
    pub ttl_seconds: Option<u64>,
    /// How long to wait for the peer to connect; `None` is the daemon default (30 s), 0 does
    /// not wait.
    pub connect_timeout_seconds: Option<u64>,
}

impl SendMode {
    /// Fails when the peer is not reachable.
    pub fn direct() -> Self {
        Self::default()
    }

    /// Queues for an offline peer.
    pub fn queued(ttl_seconds: Option<u64>) -> Self {
        Self {
            queue: true,
            ttl_seconds,
            connect_timeout_seconds: None,
        }
    }

    pub fn with_connect_timeout(mut self, seconds: u64) -> Self {
        self.connect_timeout_seconds = Some(seconds);
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SendState {
    Delivered,
    Queued,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sent {
    pub id: String,
    pub state: SendState,
}

/// One received app message.
#[derive(Debug, Clone, PartialEq)]
pub struct Incoming {
    pub id: String,
    pub device_id: PeerId,
    pub topic: String,
    pub data: Value,
    pub received_at_ms: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ChannelEvent {
    Message(Incoming),
    PeerOnline(PeerId),
    PeerOffline(PeerId),
    /// The peer list or a role changed.
    PeersChanged,
    /// A pairing with this device succeeded.
    Paired(PeerId),
    /// A queued message was delivered to `device_id`.
    Delivered {
        id: String,
        device_id: PeerId,
        topic: String,
    },
    /// A queued message will never arrive. `reason` is `ttl` or `topic not available`.
    Expired {
        id: String,
        device_id: PeerId,
        topic: String,
        reason: String,
    },
    /// This device refused a message of `device_id` for `topic`.
    Denied {
        device_id: PeerId,
        topic: String,
    },
    /// The connection ended; sent once, then the stream closes.
    Lost,
}

impl ChannelEvent {
    /// The topic of a topic-scoped event (`app.message`, `app.delivered`, `app.expired`,
    /// `app.denied`).
    pub fn topic(&self) -> Option<&str> {
        match self {
            ChannelEvent::Message(m) => Some(&m.topic),
            ChannelEvent::Delivered { topic, .. }
            | ChannelEvent::Expired { topic, .. }
            | ChannelEvent::Denied { topic, .. } => Some(topic),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Features {
    pub app_messages: bool,
}

/// Why one send did not get an ack. The daemon codes are in `channel::codes`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SendError {
    #[error("peer not connected: {0}")]
    NotConnected(String),
    /// The peer has no `app.messages` feature; answered at once.
    #[error("peer unsupported: {0}")]
    PeerUnsupported(String),
    /// The peer connected but never acknowledged.
    #[error("no ack: {0}")]
    NoAck(String),
    /// The peer has no live subscription for the topic.
    #[error("no receiver: {0}")]
    NoReceiver(String),
    /// The peer's receiver nacked the rate.
    #[error("rate limited: {0}")]
    RateLimited(String),
    /// An unknown message id (cancel).
    #[error("not found: {0}")]
    NotFound(String),
    #[error("topic not available: {0}")]
    TopicUnavailable(String),
    #[error("queue or rate limit: {0}")]
    QueueFull(String),
    #[error("invalid send: {0}")]
    Invalid(String),
    /// The peer is not paired with this device (reason `unknown-peer`).
    #[error("unknown peer: {0}")]
    UnknownPeer(String),
    #[error("daemon unavailable")]
    Unavailable,
    #[error("daemon error {code}: {message}")]
    Other { code: i64, message: String },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ChannelError {
    /// The daemon does not offer app messages.
    #[error("app messages missing")]
    Missing,
    /// The daemon lists app messages but this client cannot use them yet (provisional: gone
    /// when the real app channel is written).
    #[error("app messages not supported by this client")]
    Unsupported,
    #[error("daemon unavailable")]
    Unavailable,
    /// The daemon's own text may hold device names: it is kept in `message` but never shown
    /// by `Display` (so never logged); only the code is.
    #[error("daemon error {code}")]
    Failed { code: i64, message: String },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PairError {
    /// Wrong, expired or already used pairing.
    #[error("pairing rejected")]
    Rejected,
    #[error("daemon unavailable")]
    Unavailable,
    /// The daemon's text may hold device names: kept, never shown by `Display`.
    #[error("pairing failed")]
    Failed(String),
}
