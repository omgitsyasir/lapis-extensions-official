//! `friend.forgetPeer`: params and result (P9-core-03).

use serde::{Deserialize, Serialize};

use super::transport::TransportId;

/// Why a peer is forgotten. Informational: it is checked, and both remove at once.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Cause {
    /// The friend is blocked.
    #[default]
    Block,
    /// The friend is removed.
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
}
