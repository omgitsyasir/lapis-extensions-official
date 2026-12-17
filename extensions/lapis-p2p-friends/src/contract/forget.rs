//! `friend.forgetPeer`: params and result (P9-core-03).

use serde::{Deserialize, Serialize};

use super::transport::TransportId;

/// Unknown members are ignored.
#[derive(Debug, Clone, Deserialize)]
pub struct ForgetPeerParams {
    pub transport: TransportId,
}

/// `removed` means "no longer trusted by this device, from now".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ForgetPeerResult {
    pub removed: bool,
    /// The removal waits for queued messages; absent on the wire when false.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub deferred: bool,
}
