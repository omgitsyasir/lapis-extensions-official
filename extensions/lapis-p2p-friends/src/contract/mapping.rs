//! The per-transport result state of `friend.send`.

use serde::{Deserialize, Serialize};

use crate::channel::{SendError, SendState, Sent};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TransportState {
    Delivered,
    Queued,
    Unreachable,
}

impl TransportState {
    /// A send never fails the request: every channel error is `unreachable`.
    pub fn from_send(result: &Result<Sent, SendError>) -> Self {
        match result {
            Ok(Sent {
                state: SendState::Delivered,
                ..
            }) => TransportState::Delivered,
            Ok(Sent {
                state: SendState::Queued,
                ..
            }) => TransportState::Queued,
            Err(_) => TransportState::Unreachable,
        }
    }
}
