//! A spy around the channel the service sees: records calls and can inject trouble.
#![allow(dead_code)]

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lapis_p2p_friends::channel::{
    AppChannel, ChannelError, ChannelEvent, Features, PeerId, PeerInfo, RemoveError, RoleSnapshot,
    SendError, SendMode, Sent, TopicSpec,
};
use lapis_p2p_friends::fake::FakeNode;
use serde_json::Value;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::oneshot;
use tokio::time::Instant;

/// Wraps the channel the service sees: records calls and can inject trouble.
#[derive(Clone)]
pub struct Spy {
    pub inner: FakeNode,
    pub topic_calls: Arc<Mutex<Vec<(Instant, String)>>>,
    pub sends: Arc<Mutex<Vec<(PeerId, String)>>>,
    /// The mode of every send, in call order.
    pub modes: Arc<Mutex<Vec<SendMode>>>,
    pub peers_calls: Arc<AtomicUsize>,
    pub snapshot_calls: Arc<AtomicUsize>,
    pub remove_calls: Arc<AtomicUsize>,
    /// The next `peers` call waits for this.
    peers_gate: Arc<Mutex<Option<oneshot::Receiver<()>>>>,
    /// The next this-many `set_topic` calls fail.
    pub fail_topics: Arc<AtomicU32>,
    pub last_seen: Arc<Mutex<Option<u64>>>,
    /// Every send takes this long first (virtual time).
    pub send_delay: Arc<Mutex<Option<Duration>>>,
    /// Replaces the local device id the service sees.
    pub local_id: Arc<Mutex<Option<PeerId>>>,
    /// Subscribe without a topic filter, so the service sees messages on any topic.
    pub subscribe_all: Arc<AtomicBool>,
}

impl Spy {
    pub fn new(inner: FakeNode) -> Self {
        Self {
            inner,
            topic_calls: Arc::default(),
            sends: Arc::default(),
            modes: Arc::default(),
            peers_calls: Arc::default(),
            snapshot_calls: Arc::default(),
            remove_calls: Arc::default(),
            peers_gate: Arc::default(),
            fail_topics: Arc::default(),
            last_seen: Arc::default(),
            send_delay: Arc::default(),
            local_id: Arc::default(),
            subscribe_all: Arc::default(),
        }
    }

    /// Holds the next `peers` call until the returned sender is used or dropped.
    pub fn hold_peers(&self) -> oneshot::Sender<()> {
        let (tx, rx) = oneshot::channel();
        *self.peers_gate.lock().unwrap() = Some(rx);
        tx
    }

    /// (role snapshots read, removals tried).
    pub fn removal_calls(&self) -> (usize, usize) {
        (
            self.snapshot_calls.load(Ordering::SeqCst),
            self.remove_calls.load(Ordering::SeqCst),
        )
    }

    pub fn topic_times(&self) -> Vec<Instant> {
        self.topic_calls
            .lock()
            .unwrap()
            .iter()
            .map(|(t, _)| *t)
            .collect()
    }

    pub fn topic_names(&self) -> Vec<String> {
        self.topic_calls
            .lock()
            .unwrap()
            .iter()
            .map(|(_, n)| n.clone())
            .collect()
    }

    pub fn sent(&self) -> Vec<(PeerId, String)> {
        self.sends.lock().unwrap().clone()
    }
}

impl AppChannel for Spy {
    async fn local_id(&self) -> Result<PeerId, ChannelError> {
        let real = self.inner.local_id().await?;
        Ok(self.local_id.lock().unwrap().clone().unwrap_or(real))
    }

    async fn features(&self) -> Result<Features, ChannelError> {
        self.inner.features().await
    }

    async fn peers(&self) -> Result<Vec<PeerInfo>, ChannelError> {
        self.peers_calls.fetch_add(1, Ordering::SeqCst);
        let gate = self.peers_gate.lock().unwrap().take();
        if let Some(gate) = gate {
            let _ = gate.await;
        }
        let mut peers = self.inner.peers().await?;
        if let Some(ms) = *self.last_seen.lock().unwrap() {
            peers.iter_mut().for_each(|p| p.last_seen_at_ms = Some(ms));
        }
        Ok(peers)
    }

    async fn role_snapshot(&self) -> Result<RoleSnapshot, RemoveError> {
        self.snapshot_calls.fetch_add(1, Ordering::SeqCst);
        let snapshot = self.inner.role_snapshot().await;
        // Others run between the check and the removal, as with a real daemon.
        tokio::task::yield_now().await;
        snapshot
    }

    async fn remove_peer_if(&self, peer: &PeerId, version: &str) -> Result<(), RemoveError> {
        self.remove_calls.fetch_add(1, Ordering::SeqCst);
        self.inner.remove_peer_if(peer, version).await
    }

    async fn queued_ids(&self, peer: &PeerId) -> Result<Vec<String>, ChannelError> {
        self.inner.queued_ids(peer).await
    }

    async fn set_topic(&self, spec: TopicSpec) -> Result<(), ChannelError> {
        self.topic_calls
            .lock()
            .unwrap()
            .push((Instant::now(), spec.topic.clone()));
        let left = self.fail_topics.load(Ordering::SeqCst);
        if left > 0 {
            self.fail_topics.store(left - 1, Ordering::SeqCst);
            return Err(ChannelError::Failed {
                code: -32000,
                message: "refused".into(),
            });
        }
        self.inner.set_topic(spec).await
    }

    async fn remove_topic(&self, topic: &str) -> Result<(), ChannelError> {
        self.inner.remove_topic(topic).await
    }

    async fn send(
        &self,
        peer: &PeerId,
        topic: &str,
        data: Value,
        mode: SendMode,
    ) -> Result<Sent, SendError> {
        self.sends
            .lock()
            .unwrap()
            .push((peer.clone(), topic.to_owned()));
        self.modes.lock().unwrap().push(mode);
        let delay = *self.send_delay.lock().unwrap();
        if let Some(delay) = delay {
            tokio::time::sleep(delay).await;
        }
        self.inner.send(peer, topic, data, mode).await
    }

    async fn subscribe(
        &self,
        topics: &[String],
    ) -> Result<UnboundedReceiver<ChannelEvent>, ChannelError> {
        if self.subscribe_all.load(Ordering::SeqCst) {
            return self.inner.subscribe(&[]).await;
        }
        self.inner.subscribe(topics).await
    }
}
