//! The shared state of one fake network.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use tokio::sync::mpsc::UnboundedSender;
use tokio::time::Instant;

use super::pairing::OpenPairing;
use super::queue::Queues;
use super::rate::RateLimiter;
use super::topics::Topics;
use crate::channel::{ChannelEvent, PeerId, Role};

/// Base of `received_at_ms` (virtual time is added to it).
const EPOCH_MS: u64 = 1_700_000_000_000;

pub type Shared = Arc<Mutex<World>>;

/// Locks the world; a poisoned lock is still usable (the fake keeps no invariants across a panic).
pub fn lock(shared: &Shared) -> MutexGuard<'_, World> {
    shared.lock().unwrap_or_else(|e| e.into_inner())
}

/// A live subscription; an empty filter takes every topic.
pub struct Subscriber {
    pub tx: UnboundedSender<ChannelEvent>,
    pub topics: Vec<String>,
}

/// Ids seen from one peer: the last 1024 within 10 minutes.
const DEDUP_LEN: usize = 1024;
const DEDUP_AGE: Duration = Duration::from_secs(600);

/// A config edit that lands between a role check and the removal
/// ([`FakeNet::race_next_remove`](super::FakeNet::race_next_remove)).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RaceEdit {
    /// The named peer gets this role.
    SetRole(Role),
    /// The named peer is removed.
    Unpair,
    /// Another device is paired (an edit that does not touch the named peer).
    AddPeer(PeerId),
}

pub struct NodeState {
    pub name: String,
    /// Reachable by the other nodes (the network side).
    pub online: bool,
    /// The sidecar's connection to this node's daemon is up.
    pub connected: bool,
    /// The daemon offers app messages.
    pub app_messages: bool,
    /// A connected peer that never acknowledges (no app handler): a send times out.
    pub never_acks: bool,
    /// The role this node grants each paired peer.
    pub peers: BTreeMap<PeerId, Role>,
    /// Counts the peer edits of this node's config.
    pub config_version: u64,
    /// The daemon has config versions (v0.2.0 A6).
    pub cas: bool,
    /// One is applied at the start of each `remove_peer_if`, in order.
    pub races: VecDeque<(PeerId, RaceEdit)>,
    pub topics: Topics,
    pub subscribers: Vec<Subscriber>,
    /// Receiver dedup of message ids, per sending peer.
    pub seen: HashMap<PeerId, VecDeque<(String, Instant)>>,
}

pub struct World {
    pub nodes: HashMap<PeerId, NodeState>,
    pub pairings: HashMap<String, OpenPairing>,
    pub queues: Queues,
    pub rate: RateLimiter,
    pub started: Instant,
    next_message: u64,
    next_code: u64,
}

impl World {
    pub fn new() -> Self {
        Self {
            nodes: HashMap::new(),
            pairings: HashMap::new(),
            queues: Queues::default(),
            rate: RateLimiter::default(),
            started: Instant::now(),
            next_message: 0,
            next_code: 0,
        }
    }

    pub fn add_node(&mut self, id: &PeerId) {
        self.nodes.entry(id.clone()).or_insert_with(|| NodeState {
            name: format!("device {id}"),
            online: true,
            connected: true,
            app_messages: true,
            never_acks: false,
            peers: BTreeMap::new(),
            config_version: 0,
            cas: true,
            races: VecDeque::new(),
            topics: Topics::default(),
            subscribers: Vec::new(),
            seen: HashMap::new(),
        });
    }

    /// Applies the next queued racing edit of `owner`, if any.
    pub fn apply_race(&mut self, owner: &PeerId) {
        let Some(node) = self.nodes.get_mut(owner) else {
            return;
        };
        let Some((peer, edit)) = node.races.pop_front() else {
            return;
        };
        match edit {
            RaceEdit::SetRole(role) => {
                node.peers.insert(peer, role);
            }
            RaceEdit::Unpair => {
                node.peers.remove(&peer);
            }
            RaceEdit::AddPeer(other) => {
                node.peers.entry(other).or_insert_with(Role::restricted);
            }
        }
        node.config_version += 1;
        self.emit(owner, ChannelEvent::PeersChanged);
    }

    /// Deterministic message ids: `m1`, `m2`, ...
    pub fn next_message_id(&mut self) -> String {
        self.next_message += 1;
        format!("m{}", self.next_message)
    }

    /// Deterministic pairing codes.
    pub fn next_code(&mut self) -> String {
        self.next_code += 1;
        format!("PAIR-{:04}", self.next_code)
    }

    /// Virtual milliseconds since the world began, on top of a fixed epoch.
    pub fn now_ms(&self) -> u64 {
        let elapsed = Instant::now().saturating_duration_since(self.started);
        EPOCH_MS + u64::try_from(elapsed.as_millis()).unwrap_or(0)
    }

    /// Sends an event to every live subscriber of `to`.
    pub fn emit(&mut self, to: &PeerId, event: ChannelEvent) {
        if let Some(node) = self.nodes.get_mut(to) {
            let topic = event.topic();
            node.subscribers.retain(|sub| {
                let wanted = sub.topics.is_empty()
                    || topic.is_none_or(|t| sub.topics.iter().any(|f| f == t));
                !wanted || sub.tx.send(event.clone()).is_ok()
            });
        }
    }

    /// Whether `to` has a live subscription that takes `topic`.
    pub fn has_receiver(&self, to: &PeerId, topic: &str) -> bool {
        self.nodes.get(to).is_some_and(|n| {
            n.subscribers.iter().any(|s| {
                !s.tx.is_closed() && (s.topics.is_empty() || s.topics.iter().any(|t| t == topic))
            })
        })
    }

    /// Records `id` from `from` at `to`; false when it was already seen (a duplicate).
    pub fn first_sight(&mut self, to: &PeerId, from: &PeerId, id: &str) -> bool {
        let now = Instant::now();
        let Some(node) = self.nodes.get_mut(to) else {
            return true;
        };
        let seen = node.seen.entry(from.clone()).or_default();
        while seen
            .front()
            .is_some_and(|(_, at)| now.saturating_duration_since(*at) >= DEDUP_AGE)
        {
            seen.pop_front();
        }
        if seen.iter().any(|(known, _)| known == id) {
            return false;
        }
        seen.push_back((id.to_owned(), now));
        if seen.len() > DEDUP_LEN {
            seen.pop_front();
        }
        true
    }

    /// The nodes that list `peer` as paired.
    pub fn watchers_of(&self, peer: &PeerId) -> Vec<PeerId> {
        let mut found: Vec<PeerId> = self
            .nodes
            .iter()
            .filter(|(_, n)| n.peers.contains_key(peer))
            .map(|(id, _)| id.clone())
            .collect();
        found.sort();
        found
    }
}

impl Default for World {
    fn default() -> Self {
        Self::new()
    }
}
