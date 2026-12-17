//! The send path, in order: validate, reachable (wait, queue or fail), peer features, ack,
//! then the receiver's side (dedup, rate, topic, subscription).
//!
//! Every error carries the typed reason of `error.data.reason` (peer-not-connected,
//! peer-unsupported, no-ack, no-receiver, topic-not-available, rate-limited, queue-full,
//! invalid, not-found).

use std::time::Duration;

use serde_json::Value;
use tokio::time::Instant;

use super::queue::{ensure_retry, spawn_expiry, QueuedMessage, DEFAULT_TTL_SECONDS};
use super::world::{lock, Shared, World};
use crate::channel::{ChannelEvent, Incoming, PeerId, SendError, SendMode, SendState, Sent};
use crate::contract::limits::{check_ttl, MAX_APP_DATA_BYTES};
use crate::contract::topics::is_valid_topic;

/// How long a connected peer without an app handler takes to give up (`no-ack`).
pub const OLD_PEER_TIMEOUT: Duration = Duration::from_secs(10);
/// `connectTimeoutSeconds` when the sender gives none.
pub const DEFAULT_CONNECT_TIMEOUT_SECONDS: u64 = 30;
/// How often a send that waits for a connection looks again (virtual time).
const CONNECT_POLL: Duration = Duration::from_millis(100);

/// What the receiver did with one message.
pub enum Outcome {
    Delivered,
    RateLimited,
    TopicDenied,
    NoReceiver,
}

enum Plan {
    Done(Sent),
    Queued(Sent, Instant),
    NoAck,
    Wait,
}

pub async fn send(
    shared: &Shared,
    from: &PeerId,
    peer: &PeerId,
    topic: &str,
    data: Value,
    mode: SendMode,
    id: Option<String>,
) -> Result<Sent, SendError> {
    let wait = mode
        .connect_timeout_seconds
        .unwrap_or(DEFAULT_CONNECT_TIMEOUT_SECONDS);
    let deadline = Instant::now() + Duration::from_secs(wait);
    loop {
        let passed = Instant::now() >= deadline;
        let plan = {
            let mut world = lock(shared);
            plan(
                &mut world,
                from,
                peer,
                topic,
                &data,
                mode,
                id.clone(),
                passed,
            )?
        };
        match plan {
            Plan::Done(sent) => return Ok(sent),
            Plan::Queued(sent, expires_at) => {
                spawn_expiry(shared.clone(), expires_at);
                ensure_retry(shared, peer);
                return Ok(sent);
            }
            Plan::NoAck => {
                tokio::time::sleep(OLD_PEER_TIMEOUT).await;
                return Err(SendError::NoAck("peer did not acknowledge".into()));
            }
            Plan::Wait => {
                let left = deadline.saturating_duration_since(Instant::now());
                tokio::time::sleep(CONNECT_POLL.min(left)).await;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn plan(
    w: &mut World,
    from: &PeerId,
    peer: &PeerId,
    topic: &str,
    data: &Value,
    mode: SendMode,
    id: Option<String>,
    deadline_passed: bool,
) -> Result<Plan, SendError> {
    w.expire_due();
    let me = w.nodes.get(from).ok_or(SendError::Unavailable)?;
    if !me.connected || !me.app_messages {
        return Err(SendError::Unavailable);
    }
    if !is_valid_topic(topic) {
        return Err(SendError::Invalid("invalid topic".into()));
    }
    let bytes = serde_json::to_vec(data).map_or(usize::MAX, |v| v.len());
    if bytes > MAX_APP_DATA_BYTES {
        return Err(SendError::Invalid("data is over 64 KiB".into()));
    }
    let ttl = match (mode.queue, mode.ttl_seconds) {
        (true, Some(t)) => check_ttl(t).map_err(|e| SendError::Invalid(e.message))?,
        _ => DEFAULT_TTL_SECONDS,
    };
    if !me.peers.contains_key(peer) {
        return Err(SendError::UnknownPeer("unknown peer".into()));
    }
    let receiver = w.nodes.get(peer).ok_or(SendError::Unavailable)?;
    let (online, supported, no_ack) = (receiver.online, receiver.app_messages, receiver.never_acks);
    if !online {
        if !deadline_passed {
            return Ok(Plan::Wait);
        }
        if !mode.queue {
            return Err(SendError::NotConnected("peer not connected".into()));
        }
        return enqueue(w, from, peer, topic, data, bytes, ttl, id);
    }
    if !supported {
        return Err(SendError::PeerUnsupported(
            "peer has no app.messages".into(),
        ));
    }
    if no_ack {
        return Ok(Plan::NoAck);
    }
    let id = id.unwrap_or_else(|| w.next_message_id());
    match try_deliver(w, from, peer, &id, topic, data, true) {
        Outcome::Delivered => Ok(Plan::Done(Sent {
            id,
            state: SendState::Delivered,
        })),
        Outcome::RateLimited => Err(SendError::RateLimited("rate limited".into())),
        Outcome::TopicDenied => Err(SendError::TopicUnavailable("topic not available".into())),
        Outcome::NoReceiver if mode.queue => {
            enqueue(w, from, peer, topic, data, bytes, ttl, Some(id))
        }
        Outcome::NoReceiver => Err(SendError::NoReceiver("no receiver".into())),
    }
}

#[allow(clippy::too_many_arguments)]
fn enqueue(
    w: &mut World,
    from: &PeerId,
    peer: &PeerId,
    topic: &str,
    data: &Value,
    bytes: usize,
    ttl: u64,
    id: Option<String>,
) -> Result<Plan, SendError> {
    let id = id.unwrap_or_else(|| w.next_message_id());
    let expires_at = Instant::now() + Duration::from_secs(ttl);
    let msg = QueuedMessage {
        id: id.clone(),
        topic: topic.to_owned(),
        data: data.clone(),
        bytes,
        expires_at,
    };
    w.queues.push(from, peer, msg)?;
    Ok(Plan::Queued(
        Sent {
            id,
            state: SendState::Queued,
        },
        expires_at,
    ))
}

/// The receiver's side. A repeated id from the same peer is acknowledged and dropped (dedup);
/// then the rate (`count_rate`: direct sends only), the topic (a nack and a `Denied` event),
/// and a live subscription for the topic (`no receiver`).
pub fn try_deliver(
    w: &mut World,
    from: &PeerId,
    to: &PeerId,
    id: &str,
    topic: &str,
    data: &Value,
    count_rate: bool,
) -> Outcome {
    if !w.nodes.contains_key(to) {
        return Outcome::NoReceiver;
    }
    if !w.first_sight(to, from, id) {
        return Outcome::Delivered;
    }
    let forget = |w: &mut World| {
        if let Some(seen) = w.nodes.get_mut(to).and_then(|n| n.seen.get_mut(from)) {
            seen.pop_back();
        }
    };
    if count_rate && !w.rate.allow(from, to, Instant::now()) {
        forget(w);
        return Outcome::RateLimited;
    }
    let allowed = w
        .nodes
        .get(to)
        .is_some_and(|n| n.topics.allows(topic, from, n.peers.get(from)));
    if !allowed {
        forget(w);
        w.emit(
            to,
            ChannelEvent::Denied {
                device_id: from.clone(),
                topic: topic.to_owned(),
            },
        );
        return Outcome::TopicDenied;
    }
    if !w.has_receiver(to, topic) {
        forget(w);
        return Outcome::NoReceiver;
    }
    let incoming = Incoming {
        id: id.to_owned(),
        device_id: from.clone(),
        topic: topic.to_owned(),
        data: data.clone(),
        received_at_ms: w.now_ms(),
    };
    w.emit(to, ChannelEvent::Message(incoming));
    Outcome::Delivered
}
