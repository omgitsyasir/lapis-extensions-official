//! The notifications to core: `friend.received`, `friend.peerSeen`, `friend.transportIds`.

use serde::{Deserialize, Serialize};

use super::transport::TransportId;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReceivedParams {
    pub transport: TransportId,
    /// Base64 of the message bytes, padded.
    pub message: String,
}

/// `lastSeenAtMs` is absent (not null) while unknown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerSeenParams {
    pub transport: TransportId,
    pub online: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_seen_at_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransportIdsParams {
    pub ids: Vec<TransportId>,
}
