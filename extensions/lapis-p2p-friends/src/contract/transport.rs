//! The transport a friend is reached on: `{kind, id}` (P9-core-03).
//!
//! For lapis-p2p the kind is [`TRANSPORT_KIND`] and the id is the peer's full device id.

use serde::{Deserialize, Serialize};

use crate::channel::PeerId;
use crate::error::FriendsError;

/// The transport kind of this sidecar.
pub const TRANSPORT_KIND: &str = "p2p";
/// Longest transport id, in bytes.
pub const MAX_ID_BYTES: usize = 128;

/// `^[a-z][a-z0-9.-]{0,31}$`
pub fn is_valid_kind(kind: &str) -> bool {
    let b = kind.as_bytes();
    (1..=32).contains(&b.len())
        && b[0].is_ascii_lowercase()
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'.' | b'-'))
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TransportId {
    pub kind: String,
    pub id: String,
}

impl TransportId {
    pub fn p2p(peer: &PeerId) -> Self {
        Self {
            kind: TRANSPORT_KIND.to_owned(),
            id: peer.as_str().to_owned(),
        }
    }

    /// Core's shape rules: a valid kind and 1 to 128 bytes of id.
    pub fn validate(&self) -> Result<(), FriendsError> {
        if !is_valid_kind(&self.kind) {
            return Err(FriendsError::bad_request("transport kind is malformed"));
        }
        if self.id.is_empty() || self.id.len() > MAX_ID_BYTES {
            return Err(FriendsError::bad_request(
                "transport id must be 1 to 128 bytes",
            ));
        }
        Ok(())
    }

    /// The peer this transport names, when it is ours and a valid device id.
    pub fn to_peer_id(&self) -> Option<PeerId> {
        if self.kind != TRANSPORT_KIND {
            return None;
        }
        PeerId::parse(&self.id)
    }
}
