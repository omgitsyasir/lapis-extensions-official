//! `friend.pairStart` and `friend.pairAccept`: params and results (P9-core-03).

use serde::{Deserialize, Serialize};

use super::transport::TransportId;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairStartParams {
    pub ttl_seconds: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PairStartResult {
    /// The pairing text core embeds, opaque, in an invite.
    pub pairing: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PairAcceptParams {
    pub pairing: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PairAcceptResult {
    pub transport: TransportId,
}
