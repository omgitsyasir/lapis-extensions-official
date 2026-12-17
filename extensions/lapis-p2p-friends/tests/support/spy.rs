//! A spy around the channel the service sees: records calls, can inject trouble and events.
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
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};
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
    /// While set, every `peers` call fails with it.
    pub peers_error: Arc<Mutex<Option<ChannelError>>>,
    /// The next `peers` call waits for this.
    peers_gate: Arc<Mutex<Option<oneshot::Receiver<()>>>>,
    /// The next `peers` call reads the list, then waits for this.
    reply_gate: Arc<Mutex<Option<oneshot::Receiver<()>>>>,
    /// The next this-many `set_topic` calls fail.
    pub fail_topics: Arc<AtomicU32>,
    pub last_seen: Arc<Mutex<Option<u64>>>,
    /// Every send takes this long first (virtual time).
    pub send_delay: Arc<Mutex<Option<Duration>>>,
    /// Replaces the local device id the service sees.
    pub local_id: Arc<Mutex<Option<PeerId>>>,
    /// Subscribe without a topic filter, so the service sees messages on any topic.
    pub subscribe_all: Arc<AtomicBool>,
    /// While set, every removal fails with it.
    pub remove_error: Arc<Mutex<Option<RemoveError>>>,
    /// Every id a cancel was asked for, in call order.
    pub cancels: Arc<Mutex<Vec<String>>>,
    /// While set, every cancel fails with it.
    pub cancel_error: Arc<Mutex<Option<ChannelError>>>,
    /// While set, every role read fails with it.
    pub snapshot_error: Arc<Mutex<Option<RemoveError>>>,
    /// The next `remove_peer_if` call waits for this.
    remove_gate: Arc<Mutex<Option<oneshot::Receiver<()>>>>,
    /// The next `role_snapshot` call waits for this.
    snapshot_gate: Arc<Mutex<Option<oneshot::Receiver<()>>>>,
    /// While set, every subscription fails.
    pub fail_subscribe: Arc<AtomicBool>,
    /// Later subscriptions also take the events of [`Spy::inject`].
    merge: Arc<AtomicBool>,
    injector: Arc<Mutex<Option<UnboundedSender<ChannelEvent>>>>,
}

impl Spy {
    pub fn new(inner: FakeNode) -> Self {
        Self {
            inner,
            topic_calls: Arc::default(),
            sends: Arc::default(),
            modes: Arc::default(),
            peers_calls: Arc::default(),
            peers_error: Arc::default(),
            snapshot_calls: Arc::default(),
            remove_calls: Arc::default(),
            peers_gate: Arc::default(),
            reply_gate: Arc::default(),
            fail_topics: Arc::default(),
            last_seen: Arc::default(),
            send_delay: Arc::default(),
            local_id: Arc::default(),
            subscribe_all: Arc::default(),
            remove_error: Arc::default(),
            cancels: Arc::default(),
            cancel_error: Arc::default(),
            snapshot_error: Arc::default(),
            remove_gate: Arc::default(),
            snapshot_gate: Arc::default(),
            fail_subscribe: Arc::default(),
            merge: Arc::default(),
            injector: Arc::default(),
        }
    }

    /// Holds the next `peers` call until the returned sender is used or dropped.
    pub fn hold_peers(&self) -> oneshot::Sender<()> {
        let (tx, rx) = oneshot::channel();
        *self.peers_gate.lock().unwrap() = Some(rx);
        tx
    }

    /// The next `peers` call reads the list at once and answers it only once released.
    pub fn hold_peers_reply(&self) -> oneshot::Sender<()> {
        let (tx, rx) = oneshot::channel();
        *self.reply_gate.lock().unwrap() = Some(rx);
        tx
    }

    /// Holds the next removal until the returned sender is used or dropped.
    pub fn hold_removes(&self) -> oneshot::Sender<()> {
        let (tx, rx) = oneshot::channel();
        *self.remove_gate.lock().unwrap() = Some(rx);
        tx
    }

    /// Holds the next role read until the returned sender is used or dropped.
    pub fn hold_snapshots(&self) -> oneshot::Sender<()> {
        let (tx, rx) = oneshot::channel();
        *self.snapshot_gate.lock().unwrap() = Some(rx);
        tx
    }

    /// Call before the service subscribes.
    pub fn merge_events(&self) {
        self.merge.store(true, Ordering::SeqCst);
    }

    /// An event as if the daemon had sent it.
    pub fn inject(&self, event: ChannelEvent) {
        let injector = self.injector.lock().unwrap();
        let _ = injector
            .as_ref()
            .expect("a merged subscription")
            .send(event);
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

    pub fn cancelled(&self) -> Vec<String> {
        self.cancels.lock().unwrap().clone()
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
        let error = self.peers_error.lock().unwrap().clone();
        if let Some(error) = error {
            return Err(error);
        }
        let mut peers = self.inner.peers().await?;
        let gate = self.reply_gate.lock().unwrap().take();
        if let Some(gate) = gate {
            let _ = gate.await;
        }
        if let Some(ms) = *self.last_seen.lock().unwrap() {
            peers.iter_mut().for_each(|p| p.last_seen_at_ms = Some(ms));
        }
        Ok(peers)
    }

    async fn role_snapshot(&self) -> Result<RoleSnapshot, RemoveError> {
        self.snapshot_calls.fetch_add(1, Ordering::SeqCst);
        let gate = self.snapshot_gate.lock().unwrap().take();
        if let Some(gate) = gate {
            let _ = gate.await;
        }
        let snapshot = self.inner.role_snapshot().await;
        // Others run between the check and the removal, as with a real daemon.
        tokio::task::yield_now().await;
        match self.snapshot_error.lock().unwrap().clone() {
            Some(error) => Err(error),
            None => snapshot,
        }
    }

    async fn remove_peer_if(&self, peer: &PeerId, version: &str) -> Result<(), RemoveError> {
        self.remove_calls.fetch_add(1, Ordering::SeqCst);
        let gate = self.remove_gate.lock().unwrap().take();
        if let Some(gate) = gate {
            let _ = gate.await;
        }
        let error = self.remove_error.lock().unwrap().clone();
        if let Some(error) = error {
            return Err(error);
        }
        self.inner.remove_peer_if(peer, version).await
    }

    async fn queued_ids(&self, peer: &PeerId) -> Result<Vec<String>, ChannelError> {
        self.inner.queued_ids(peer).await
    }

    async fn cancel_queued(&self, id: &str) -> Result<(), ChannelError> {
        self.cancels.lock().unwrap().push(id.to_owned());
        let error = self.cancel_error.lock().unwrap().clone();
        if let Some(error) = error {
            return Err(error);
        }
        self.inner.cancel_queued(id).await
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
        if self.fail_subscribe.load(Ordering::SeqCst) {
            return Err(ChannelError::Unavailable);
        }
        let all = self.subscribe_all.load(Ordering::SeqCst);
        let topics = if all { &[] } else { topics };
        let mut events = self.inner.subscribe(topics).await?;
        if !self.merge.load(Ordering::SeqCst) {
            return Ok(events);
        }
        let (tx, merged) = unbounded_channel();
        *self.injector.lock().unwrap() = Some(tx.clone());
        tokio::spawn(async move {
            while let Some(event) = events.recv().await {
                if tx.send(event).is_err() {
                    break;
                }
            }
        });
        Ok(merged)
    }
}
