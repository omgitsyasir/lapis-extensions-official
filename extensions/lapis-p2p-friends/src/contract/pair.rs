//! `friend.pairStart` and `friend.pairAccept`: params and results (P9-core-03).

use serde::{Deserialize, Serialize};

use super::transport::TransportId;
use crate::channel::PeerId;

/// The device a `lapis://pair` invite names (its `id`); `None` for anything else, such as a
/// short LAN code.
pub fn invited_peer(pairing: &str) -> Option<PeerId> {
    let query = pairing.trim().strip_prefix("lapis://pair?")?;
    let id = query.split('&').find_map(|part| part.strip_prefix("id="))?;
    PeerId::parse(id)
}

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
