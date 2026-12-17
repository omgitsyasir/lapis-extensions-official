//! `Pairing` for the fake: single-use codes with a virtual-time lifetime.

use std::time::Duration;

use tokio::time::Instant;

use super::world::{lock, World};
use super::FakeNode;
use crate::channel::{ChannelEvent, PairError, Pairing, PeerId, Role};
use crate::contract::limits::MAX_TTL_SECONDS;
use crate::contract::pair::invited_peer;

pub struct OpenPairing {
    pub inviter: PeerId,
    pub expires_at: Instant,
}

/// Pairs two nodes, each granting the other `restricted` unless a role is already set.
pub fn pair_nodes(w: &mut World, a: &PeerId, b: &PeerId) {
    for (owner, peer) in [(a, b), (b, a)] {
        if let Some(node) = w.nodes.get_mut(owner) {
            node.peers
                .entry(peer.clone())
                .or_insert_with(Role::restricted);
            node.config_version += 1;
        }
        w.emit(owner, ChannelEvent::PeersChanged);
    }
}

impl Pairing for FakeNode {
    async fn pair_start(&self, ttl_seconds: u64) -> Result<String, PairError> {
        if !(1..=MAX_TTL_SECONDS).contains(&ttl_seconds) {
            return Err(PairError::Failed("ttl out of range".into()));
        }
        let mut w = lock(&self.shared);
        if !w.nodes.get(&self.id).is_some_and(|n| n.connected) {
            return Err(PairError::Unavailable);
        }
        // An invite of the daemon's shape: it names the inviter.
        let code = format!("lapis://pair?v=1&id={}&k={}", self.id, w.next_code());
        let open = OpenPairing {
            inviter: self.id.clone(),
            expires_at: Instant::now() + Duration::from_secs(ttl_seconds),
        };
        w.pairings.insert(code.clone(), open);
        Ok(code)
    }

    async fn pair_accept(&self, pairing: &str) -> Result<PeerId, PairError> {
        let mut w = lock(&self.shared);
        if !w.nodes.get(&self.id).is_some_and(|n| n.connected) {
            return Err(PairError::Unavailable);
        }
        // Like the daemon, before anything else (the invite stays usable): a device that is
        // still trusted is not paired again.
        let trusted = invited_peer(pairing).is_some_and(|inviter| {
            let node = w.nodes.get(&self.id);
            node.is_some_and(|n| n.peers.contains_key(&inviter))
        });
        if trusted {
            return Err(PairError::Failed("already paired with this device".into()));
        }
        let Some(open) = w.pairings.remove(pairing) else {
            return Err(PairError::Rejected);
        };
        if Instant::now() >= open.expires_at {
            return Err(PairError::Rejected);
        }
        if open.inviter == self.id {
            return Err(PairError::Failed("cannot pair with itself".into()));
        }
        pair_nodes(&mut w, &open.inviter, &self.id);
        w.emit(&open.inviter, ChannelEvent::Paired(self.id.clone()));
        w.emit(&self.id, ChannelEvent::Paired(open.inviter.clone()));
        Ok(open.inviter)
    }
}
