//! `friend.forgetPeer`: params and result (P9-core-03).

use serde::{Deserialize, Serialize};

use super::transport::TransportId;

/// Why a peer is forgotten.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Cause {
    /// The friend is blocked: the removal never waits for queued messages.
    #[default]
    Block,
    /// The friend is removed: the removal waits for the queued messages.
    Remove,
}

/// Unknown members are ignored.
#[derive(Debug, Clone, Deserialize)]
pub struct ForgetPeerParams {
    pub transport: TransportId,
    /// Absent means `block`; `null` and unknown values are refused.
    #[serde(default)]
    pub cause: Cause,
}

/// `removed` means "no longer trusted by this device, from now".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ForgetPeerResult {
    pub removed: bool,
    /// The removal waits for queued messages; absent on the wire when false.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub deferred: bool,
}
