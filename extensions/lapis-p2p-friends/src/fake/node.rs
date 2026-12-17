//! `AppChannel` for one fake node, plus the queue inspection the sidecar does not use.

use serde_json::Value;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};

use super::deliver;
use super::queue::{self, Pending};
use super::world::{lock, NodeState, Subscriber, World};
use super::FakeNode;
use crate::channel::{
    AppChannel, ChannelError, ChannelEvent, Features, PeerId, PeerInfo, RemoveError, RoleSnapshot,
    SendError, SendMode, Sent, TopicSpec, INVALID,
};
use crate::contract::topics::is_valid_topic;

/// The node, when its connection to the sidecar is up.
fn up<'a>(w: &'a World, id: &PeerId) -> Result<&'a NodeState, ChannelError> {
    w.nodes
        .get(id)
        .filter(|n| n.connected)
        .ok_or(ChannelError::Unavailable)
}

fn up_mut<'a>(w: &'a mut World, id: &PeerId) -> Result<&'a mut NodeState, ChannelError> {
    w.nodes
        .get_mut(id)
        .filter(|n| n.connected)
        .ok_or(ChannelError::Unavailable)
}

fn version_text(node: &NodeState) -> String {
    format!("{:016x}", node.config_version)
}

impl AppChannel for FakeNode {
    async fn local_id(&self) -> Result<PeerId, ChannelError> {
        up(&lock(&self.shared), &self.id)?;
        Ok(self.id.clone())
    }

    async fn features(&self) -> Result<Features, ChannelError> {
        let w = lock(&self.shared);
        Ok(Features {
            app_messages: up(&w, &self.id)?.app_messages,
        })
    }

    async fn peers(&self) -> Result<Vec<PeerInfo>, ChannelError> {
        let w = lock(&self.shared);
        let node = up(&w, &self.id)?;
        Ok(node
            .peers
            .iter()
            .map(|(id, role)| PeerInfo {
                device_id: id.clone(),
                name: w.nodes.get(id).map_or_else(String::new, |n| n.name.clone()),
                role: role.clone(),
                online: w.nodes.get(id).is_some_and(|n| n.online),
                last_seen_at_ms: None,
                // Features come with a connection (v0.2.0 A1): none for an offline peer.
                features: if w.nodes.get(id).is_some_and(|n| n.online && n.app_messages) {
                    vec!["app.messages".to_owned()]
                } else {
                    Vec::new()
                },
            })
            .collect())
    }

    async fn role_snapshot(&self) -> Result<RoleSnapshot, RemoveError> {
        let w = lock(&self.shared);
        let node = up(&w, &self.id).map_err(|_| RemoveError::Unavailable)?;
        if !node.cas {
            return Err(RemoveError::Unsupported);
        }
        Ok(RoleSnapshot {
            version: version_text(node),
            roles: node.peers.clone(),
        })
    }

    async fn remove_peer_if(&self, peer: &PeerId, version: &str) -> Result<(), RemoveError> {
        let mut w = lock(&self.shared);
        up(&w, &self.id).map_err(|_| RemoveError::Unavailable)?;
        w.apply_race(&self.id);
        let node = up_mut(&mut w, &self.id).map_err(|_| RemoveError::Unavailable)?;
        if !node.cas {
            return Err(RemoveError::Unsupported);
        }
        if version != version_text(node) {
            return Err(RemoveError::Stale);
        }
        if node.peers.remove(peer).is_none() {
            return Err(RemoveError::NotFound);
        }
        node.config_version += 1;
        w.emit(&self.id, ChannelEvent::PeersChanged);
        Ok(())
    }

    async fn queued_ids(&self, peer: &PeerId) -> Result<Vec<String>, ChannelError> {
        let mut w = lock(&self.shared);
        if !up(&w, &self.id)?.app_messages {
            return Err(ChannelError::Missing);
        }
        w.expire_due();
        let pending = w.queues.pending(&self.id).into_iter();
        Ok(pending
            .filter(|p| &p.device_id == peer)
            .map(|p| p.id)
            .collect())
    }

    async fn cancel_queued(&self, id: &str) -> Result<(), ChannelError> {
        match self.cancel(id) {
            Ok(()) | Err(SendError::NotFound(_)) => Ok(()),
            Err(_) => Err(ChannelError::Unavailable),
        }
    }

    async fn set_topic(&self, spec: TopicSpec) -> Result<(), ChannelError> {
        let mut w = lock(&self.shared);
        let node = up_mut(&mut w, &self.id)?;
        if !node.app_messages {
            return Err(ChannelError::Missing);
        }
        if !is_valid_topic(&spec.topic) {
            return Err(ChannelError::Failed {
                code: INVALID,
                message: "invalid topic".into(),
            });
        }
        node.topics.set(&spec);
        Ok(())
    }

    async fn remove_topic(&self, topic: &str) -> Result<(), ChannelError> {
        let mut w = lock(&self.shared);
        let node = up_mut(&mut w, &self.id)?;
        if !node.app_messages {
            return Err(ChannelError::Missing);
        }
        node.topics.remove(topic);
        Ok(())
    }

    async fn send(
        &self,
        peer: &PeerId,
        topic: &str,
        data: Value,
        mode: SendMode,
    ) -> Result<Sent, SendError> {
        deliver::send(&self.shared, &self.id, peer, topic, data, mode, None).await
    }

    async fn subscribe(
        &self,
        topics: &[String],
    ) -> Result<UnboundedReceiver<ChannelEvent>, ChannelError> {
        let mut w = lock(&self.shared);
        // Peer events work without app messages, as on a daemon that predates them; such a
        // node never receives a message.
        let node = up_mut(&mut w, &self.id)?;
        let (tx, rx) = unbounded_channel();
        node.subscribers.push(Subscriber {
            tx,
            topics: topics.to_vec(),
        });
        let online = node.online;
        drop(w);
        if online {
            queue::flush(&self.shared, &self.id);
        }
        Ok(rx)
    }
}

impl FakeNode {
    /// The messages this node has queued for offline peers, per peer in queue order.
    pub fn pending(&self) -> Result<Vec<Pending>, SendError> {
        let mut w = lock(&self.shared);
        up(&w, &self.id).map_err(|_| SendError::Unavailable)?;
        w.expire_due();
        Ok(w.queues.pending(&self.id))
    }

    /// Removes one queued message; an unknown id is `-32602`.
    pub fn cancel(&self, id: &str) -> Result<(), SendError> {
        let mut w = lock(&self.shared);
        up(&w, &self.id).map_err(|_| SendError::Unavailable)?;
        w.expire_due();
        if w.queues.cancel(&self.id, id) {
            Ok(())
        } else {
            Err(SendError::NotFound("unknown message id".into()))
        }
    }

    /// Test hook: a send with a chosen message id (a retry after a lost ack repeats an id).
    pub async fn send_with_id(
        &self,
        peer: &PeerId,
        topic: &str,
        data: Value,
        mode: SendMode,
        id: &str,
    ) -> Result<Sent, SendError> {
        deliver::send(
            &self.shared,
            &self.id,
            peer,
            topic,
            data,
            mode,
            Some(id.to_owned()),
        )
        .await
    }

    /// The topics registered on this node.
    pub fn topics(&self) -> Vec<TopicSpec> {
        lock(&self.shared)
            .nodes
            .get(&self.id)
            .map(|n| n.topics.list())
            .unwrap_or_default()
    }

    /// The raw registration of an app that lists device ids (allow list by DeviceID).
    pub fn allow_peers(&self, topic: &str, peers: &[PeerId]) {
        if let Some(n) = lock(&self.shared).nodes.get_mut(&self.id) {
            n.topics.allow_peers(topic, peers);
        }
    }

    /// The raw registration of an app that allows every trusted (paired) peer.
    pub fn allow_all_trusted(&self, topic: &str) {
        if let Some(n) = lock(&self.shared).nodes.get_mut(&self.id) {
            n.topics.allow_all_trusted(topic);
        }
    }
}
