//! An in-process lapis-p2p network for tests (cargo feature `fake`).
//!
//! [`FakeNet`] is the world; [`FakeNode`] is one device's daemon and implements
//! [`AppChannel`](crate::channel::AppChannel) and [`Pairing`](crate::channel::Pairing). Time is
//! tokio's: tests run under `start_paused` and move it with `tokio::time::advance`.
//!
//! Modelled behaviour (handover `p2p-app-messages.md` section 1 and "Requested by P9-ext-01"):
//!
//! - send validation: topic pattern, data over 64 KiB encoded, unknown or unpaired peer
//!   (`-32602`); a bad ttl is `-32602`. Every error has a typed reason (v0.2.0 A7).
//! - an offline peer: the send waits `connectTimeoutSeconds` (default 30, 0 no wait), then is
//!   `-32003` peer-not-connected, or queued when the send asks for it. A peer without the
//!   `app.messages` feature is `-32003` peer-unsupported at once; a connected peer without a
//!   handler (`set_never_acks`) gives `no-ack` after 10 virtual seconds.
//! - a peer with no live subscription for the topic nacks `no receiver` (`-32003`); a queued
//!   message then stays queued (retried on subscribe, on connect and every 60 s).
//! - the receiver drops a repeated message id of one peer (last 1024 within 10 minutes) but
//!   still acknowledges it.
//! - a missing or forbidden topic is an immediate nack (`-32005`, same message) and the receiver
//!   sees a `Denied` event. Topics allow by role (every paired peer of that role, now and later,
//!   never an unpaired one), by device id, or all trusted peers (every paired peer, restricted
//!   included: pairing is the trust).
//! - typed topic helpers set (replaces the whole entry), remove and list, idempotent per topic.
//! - the queue: in order on reconnect with `Delivered` events, ttl expiry with `Expired`, 256
//!   messages and 4 MiB per peer (`-32002`), pending and cancel (see `queue.rs`). A message
//!   the receiver cannot take yet (no receiver, rate limited) stays at its place; nothing
//!   overtakes it. A peer without `app.messages` is never flushed to.
//! - a receiver rate limit of 50 messages per second per peer across topics (`-32002` reason
//!   rate-limited, see `rate.rs`).
//! - config versions (v0.2.0 A6): every peer edit changes a node's version; `remove_peer_if`
//!   removes only at the current one. A node can lack them (`set_config_cas`), and a test can
//!   land an edit between a role check and the removal (`race_next_remove`).
//! - a queue is never flushed to a peer the sender no longer trusts; it expires at its ttl.
//! - per node: the app-messages feature flag, a dropped and restored connection (`Lost`, then
//!   `Unavailable`), a daemon restart (open pairings are lost; topics are config and queues are
//!   on disk, so both survive) and single-use pairing codes with a virtual-time lifetime.
//!
//! The fake has no wire literals of the real daemon and no wall-clock calls.

mod deliver;
mod node;
mod pairing;
mod queue;
mod rate;
mod topics;
mod world;

pub use queue::Pending;
pub use world::RaceEdit;

use std::sync::{Arc, Mutex};

use world::{lock, Shared, World};

use crate::channel::{ChannelEvent, PeerId, Role};

/// The shared world.
#[derive(Clone)]
pub struct FakeNet {
    shared: Shared,
}

/// One device's daemon.
#[derive(Clone)]
pub struct FakeNode {
    pub(crate) id: PeerId,
    pub(crate) shared: Shared,
}

impl FakeNet {
    pub fn new() -> Self {
        Self {
            shared: Arc::new(Mutex::new(World::new())),
        }
    }

    /// Adds a device (online, connected, app messages available). Panics on an invalid id.
    pub fn add_node(&self, id: &str) -> FakeNode {
        let id = PeerId::parse(id).unwrap_or_else(|| panic!("invalid fake device id {id:?}"));
        lock(&self.shared).add_node(&id);
        FakeNode {
            id,
            shared: self.shared.clone(),
        }
    }

    /// Pairs two devices, each granting the other `restricted` (existing roles are kept).
    pub fn pair(&self, a: &FakeNode, b: &FakeNode) {
        pairing::pair_nodes(&mut lock(&self.shared), &a.id, &b.id);
    }

    /// Removes the pairing on both sides.
    pub fn unpair(&self, a: &FakeNode, b: &FakeNode) {
        self.remove_peer(a, b);
        self.remove_peer(b, a);
    }

    /// `owner` forgets `peer` (one side only).
    pub fn remove_peer(&self, owner: &FakeNode, peer: &FakeNode) {
        let mut w = lock(&self.shared);
        if let Some(n) = w.nodes.get_mut(&owner.id) {
            n.peers.remove(&peer.id);
            n.config_version += 1;
        }
        w.emit(&owner.id, ChannelEvent::PeersChanged);
    }

    /// The role `owner` grants `peer`.
    pub fn set_role(&self, owner: &FakeNode, peer: &FakeNode, role: Role) {
        let mut w = lock(&self.shared);
        if let Some(n) = w.nodes.get_mut(&owner.id) {
            n.peers.insert(peer.id.clone(), role);
            n.config_version += 1;
        }
        w.emit(&owner.id, ChannelEvent::PeersChanged);
    }

    /// Whether `node`'s daemon has config versions; without them it removes no peer.
    pub fn set_config_cas(&self, node: &FakeNode, available: bool) {
        if let Some(n) = lock(&self.shared).nodes.get_mut(&node.id) {
            n.cas = available;
        }
    }

    /// Queues an edit of `owner`'s config about `peer`: one queued edit lands at the start of
    /// each following `remove_peer_if`, after the role was read.
    pub fn race_next_remove(&self, owner: &FakeNode, peer: &FakeNode, edit: RaceEdit) {
        if let Some(n) = lock(&self.shared).nodes.get_mut(&owner.id) {
            n.races.push_back((peer.id.clone(), edit));
        }
    }

    /// Whether the other devices can reach `node`. Going online delivers what is queued for it.
    pub fn set_online(&self, node: &FakeNode, online: bool) {
        let mut w = lock(&self.shared);
        let Some(n) = w.nodes.get_mut(&node.id) else {
            return;
        };
        if n.online == online {
            return;
        }
        n.online = online;
        for watcher in w.watchers_of(&node.id) {
            let event = if online {
                ChannelEvent::PeerOnline(node.id.clone())
            } else {
                ChannelEvent::PeerOffline(node.id.clone())
            };
            w.emit(&watcher, event);
        }
        if online {
            drop(w);
            queue::flush(&self.shared, &node.id);
        }
    }

    /// A connected peer without an app handler never acknowledges: a send gives up with `no-ack`
    /// after 10 virtual seconds.
    pub fn set_never_acks(&self, node: &FakeNode, never: bool) {
        if let Some(n) = lock(&self.shared).nodes.get_mut(&node.id) {
            n.never_acks = never;
        }
    }

    /// Whether the daemon offers app messages. Gaining the feature delivers what is queued
    /// for the node (it was held back while the feature was missing).
    pub fn set_app_messages(&self, node: &FakeNode, available: bool) {
        let online = {
            let mut w = lock(&self.shared);
            let Some(n) = w.nodes.get_mut(&node.id) else {
                return;
            };
            n.app_messages = available;
            n.online
        };
        if available && online {
            queue::flush(&self.shared, &node.id);
        }
    }

    /// Ends the connection to the node's daemon: subscribers get `Lost`, calls are `Unavailable`.
    pub fn drop_connection(&self, node: &FakeNode) {
        let mut w = lock(&self.shared);
        if let Some(n) = w.nodes.get_mut(&node.id) {
            n.connected = false;
        }
        lose(&mut w, &node.id);
    }

    pub fn restore_connection(&self, node: &FakeNode) {
        if let Some(n) = lock(&self.shared).nodes.get_mut(&node.id) {
            n.connected = true;
        }
    }

    /// A daemon restart: subscribers get `Lost` and open pairings are gone; registered topics
    /// are daemon config and queued messages are on disk, so both survive. The connection can
    /// be opened again at once.
    pub fn restart(&self, node: &FakeNode) {
        let mut w = lock(&self.shared);
        w.pairings.retain(|_, p| p.inviter != node.id);
        if let Some(n) = w.nodes.get_mut(&node.id) {
            n.connected = true;
        }
        lose(&mut w, &node.id);
    }
}

impl Default for FakeNet {
    fn default() -> Self {
        Self::new()
    }
}

fn lose(w: &mut World, id: &PeerId) {
    w.emit(id, ChannelEvent::Lost);
    if let Some(n) = w.nodes.get_mut(id) {
        n.subscribers.clear();
    }
}

impl FakeNode {
    pub fn id(&self) -> &PeerId {
        &self.id
    }
}
