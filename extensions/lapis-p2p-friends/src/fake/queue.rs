//! The sender-side queue of a peer that is offline: in-order delivery on reconnect, TTL expiry
//! on virtual time, caps and pending/cancel (handover section 1, "queue").

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::time::Duration;

use serde_json::Value;
use tokio::time::Instant;

use super::deliver::{try_deliver, Outcome};
use super::world::{lock, Shared, World};
use crate::channel::{ChannelEvent, PeerId, SendError};

/// Queue lifetime when the sender gives none.
pub const DEFAULT_TTL_SECONDS: u64 = 86_400;
/// Messages queued per sender and peer.
pub const MAX_MESSAGES: usize = 256;
/// Encoded bytes queued per sender and peer (4 MiB).
pub const MAX_BYTES: usize = 4 * 1024 * 1024;

pub struct QueuedMessage {
    pub id: String,
    pub topic: String,
    pub data: Value,
    pub bytes: usize,
    pub expires_at: Instant,
}

/// What `pending` lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pending {
    pub id: String,
    pub device_id: PeerId,
    pub topic: String,
    pub bytes: usize,
}

#[derive(Default)]
pub struct Queues {
    map: BTreeMap<(PeerId, PeerId), VecDeque<QueuedMessage>>,
    /// Receivers with a retry task running.
    retrying: BTreeSet<PeerId>,
}

impl Queues {
    /// Adds a message, or `-32002` when the peer's queue is full by count or by bytes.
    pub fn push(
        &mut self,
        from: &PeerId,
        to: &PeerId,
        msg: QueuedMessage,
    ) -> Result<(), SendError> {
        let queue = self.map.entry((from.clone(), to.clone())).or_default();
        let bytes: usize = queue.iter().map(|m| m.bytes).sum();
        if queue.len() >= MAX_MESSAGES || bytes + msg.bytes > MAX_BYTES {
            return Err(SendError::QueueFull("queue is full".into()));
        }
        queue.push_back(msg);
        Ok(())
    }

    /// Puts a message back at the end of its queue (no caps: it was already counted).
    fn restore(&mut self, from: &PeerId, to: &PeerId, msg: QueuedMessage) {
        self.map
            .entry((from.clone(), to.clone()))
            .or_default()
            .push_back(msg);
    }

    fn has_queued_for(&self, to: &PeerId) -> bool {
        self.map.iter().any(|((_, t), q)| t == to && !q.is_empty())
    }

    /// Everything queued for `to`, per sender in queue order.
    fn take_for(&mut self, to: &PeerId) -> Vec<(PeerId, QueuedMessage)> {
        let keys: Vec<_> = self.map.keys().filter(|(_, t)| t == to).cloned().collect();
        let mut out = Vec::new();
        for key in keys {
            for msg in self.map.remove(&key).unwrap_or_default() {
                out.push((key.0.clone(), msg));
            }
        }
        out
    }

    fn take_expired(&mut self, now: Instant) -> Vec<(PeerId, PeerId, QueuedMessage)> {
        let mut out = Vec::new();
        for ((from, to), queue) in &mut self.map {
            let (dead, alive): (VecDeque<_>, VecDeque<_>) = std::mem::take(queue)
                .into_iter()
                .partition(|m| m.expires_at <= now);
            *queue = alive;
            out.extend(dead.into_iter().map(|m| (from.clone(), to.clone(), m)));
        }
        out
    }

    pub fn pending(&self, from: &PeerId) -> Vec<Pending> {
        self.map
            .iter()
            .filter(|((f, _), _)| f == from)
            .flat_map(|((_, to), queue)| {
                queue.iter().map(|m| Pending {
                    id: m.id.clone(),
                    device_id: to.clone(),
                    topic: m.topic.clone(),
                    bytes: m.bytes,
                })
            })
            .collect()
    }

    pub fn cancel(&mut self, from: &PeerId, id: &str) -> bool {
        for ((f, _), queue) in &mut self.map {
            if f == from {
                if let Some(pos) = queue.iter().position(|m| m.id == id) {
                    queue.remove(pos);
                    return true;
                }
            }
        }
        false
    }
}

impl World {
    /// Drops every message whose lifetime is over and tells its sender.
    pub fn expire_due(&mut self) {
        let now = Instant::now();
        for (from, to, msg) in self.queues.take_expired(now) {
            self.emit(
                &from,
                ChannelEvent::Expired {
                    id: msg.id,
                    device_id: to,
                    reason: "ttl".into(),
                },
            );
        }
    }

    /// `to` is online (or subscribed): delivers its queued messages in order. A message with no
    /// receiver stays queued; a topic the receiver does not offer ends it with `Expired`.
    pub fn flush_to(&mut self, to: &PeerId) {
        self.expire_due();
        for (from, msg) in self.queues.take_for(to) {
            match try_deliver(self, &from, to, &msg.id, &msg.topic, &msg.data, false) {
                Outcome::Delivered => self.emit(
                    &from,
                    ChannelEvent::Delivered {
                        id: msg.id,
                        device_id: to.clone(),
                    },
                ),
                Outcome::NoReceiver | Outcome::RateLimited => self.queues.restore(&from, to, msg),
                Outcome::TopicDenied => self.emit(
                    &from,
                    ChannelEvent::Expired {
                        id: msg.id,
                        device_id: to.clone(),
                        reason: "topic-not-available".into(),
                    },
                ),
            }
        }
    }
}

/// How often a message with no receiver is tried again.
const RETRY_EVERY: Duration = Duration::from_secs(60);

/// Delivers what is queued for `to`, and keeps retrying every 60 virtual seconds while
/// something is still queued for an online `to`.
pub fn flush(shared: &Shared, to: &PeerId) {
    lock(shared).flush_to(to);
    ensure_retry(shared, to);
}

/// Starts the retry task for `to` when it is needed and not yet running.
pub fn ensure_retry(shared: &Shared, to: &PeerId) {
    {
        let mut w = lock(shared);
        let online = w.nodes.get(to).is_some_and(|n| n.online);
        if !online || !w.queues.has_queued_for(to) || !w.queues.retrying.insert(to.clone()) {
            return;
        }
    }
    let (shared, to) = (shared.clone(), to.clone());
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(RETRY_EVERY).await;
            let mut w = lock(&shared);
            let online = w.nodes.get(&to).is_some_and(|n| n.online);
            if online {
                w.flush_to(&to);
            }
            if !online || !w.queues.has_queued_for(&to) {
                w.queues.retrying.remove(&to);
                break;
            }
        }
    });
}

/// Expires the message when its lifetime ends, even if nobody calls the fake again.
pub fn spawn_expiry(shared: Shared, expires_at: Instant) {
    tokio::spawn(async move {
        tokio::time::sleep_until(expires_at).await;
        lock(&shared).expire_due();
    });
}
