//! `friend.send`: params and result (P9-core-03).

use serde::{Deserialize, Serialize};

use super::mapping::TransportState;
use super::transport::TransportId;

/// Whose content the message is; core states it on every send. It decides the topic, and
/// `own` content goes only to a peer that is an own device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    Own,
    Friend,
}

/// Unknown members are ignored. `userId` is core's; the sidecar never uses it.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SendParams {
    #[serde(default)]
    pub user_id: String,
    pub transport_ids: Vec<TransportId>,
    /// Base64 of the signed envelope.
    pub message: String,
    /// Required: a missing or unknown scope is a bad request, never a default.
    pub scope: Scope,
    /// Queue for an offline peer for this long; absent means never queue.
    #[serde(default)]
    pub ttl_seconds: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TransportResult {
    pub transport: TransportId,
    pub state: TransportState,
}

/// One result per transport of the request, in request order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SendResult {
    pub results: Vec<TransportResult>,
}
