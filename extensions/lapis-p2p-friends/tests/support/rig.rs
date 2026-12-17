//! The service rig: a fake world with the sidecar's own daemon (`me`), a restricted friend, a
//! second friend and an own device, plus a spy around the channel the service sees.
#![allow(dead_code)]

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lapis_p2p_friends::channel::{
    AppChannel, ChannelError, ChannelEvent, Features, PeerId, PeerInfo, Role, SendError, SendMode,
    Sent, TopicSpec,
};
use lapis_p2p_friends::contract::send::SendParams;
use lapis_p2p_friends::contract::topics::{REGISTRATIONS, TOPIC_FRIENDS, TOPIC_OWN};
use lapis_p2p_friends::contract::wrapper::to_base64;
use lapis_p2p_friends::contract::TransportId;
use lapis_p2p_friends::fake::{FakeNet, FakeNode};
use lapis_p2p_friends::service::{Deps, Notification, Service};
use serde_json::Value;
use tokio::sync::mpsc::{Receiver, UnboundedReceiver};
use tokio::time::Instant;

use super::settle;

/// Wraps the channel the service sees: records calls and can inject trouble.
#[derive(Clone)]
pub struct Spy {
    pub inner: FakeNode,
    pub topic_calls: Arc<Mutex<Vec<(Instant, String)>>>,
    pub sends: Arc<Mutex<Vec<(PeerId, String)>>>,
    /// The mode of every send, in call order.
    pub modes: Arc<Mutex<Vec<SendMode>>>,
    pub peers_calls: Arc<AtomicUsize>,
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
            fail_topics: Arc::default(),
            last_seen: Arc::default(),
            send_delay: Arc::default(),
            local_id: Arc::default(),
            subscribe_all: Arc::default(),
        }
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
        let mut peers = self.inner.peers().await?;
        if let Some(ms) = *self.last_seen.lock().unwrap() {
            peers.iter_mut().for_each(|p| p.last_seen_at_ms = Some(ms));
        }
        Ok(peers)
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

pub type TestService = Service<Spy, FakeNode>;

pub struct Rig {
    pub net: FakeNet,
    pub me: FakeNode,
    pub friend: FakeNode,
    pub friend2: FakeNode,
    pub own: FakeNode,
    pub spy: Spy,
    pub service: TestService,
    pub notes: Receiver<Notification>,
    pub logs: Arc<Mutex<Vec<String>>>,
}

impl Rig {
    /// The world and the service, not started. `friend` and `own` are paired with `me`
    /// (`own` as a full device on both sides); `friend2` is a stranger.
    pub fn new() -> Self {
        Self::with_queue(Deps::DEFAULT_QUEUE)
    }

    pub fn with_queue(queue: usize) -> Self {
        let net = FakeNet::new();
        let me = net.add_node("ME-0001");
        let friend = net.add_node("FRIEND-0002");
        let friend2 = net.add_node("FRIENDTWO-0003");
        let own = net.add_node("OWN-0004");
        net.pair(&me, &friend);
        net.pair(&me, &own);
        net.set_role(&me, &own, Role::full());
        net.set_role(&own, &me, Role::full());
        let spy = Spy::new(me.clone());
        let logs: Arc<Mutex<Vec<String>>> = Arc::default();
        let sink = logs.clone();
        let mut deps = Deps::new(Arc::new(move |line| {
            sink.lock().unwrap().push(line.to_owned())
        }));
        deps.queue = queue;
        let (service, notes) = Service::new(spy.clone(), me.clone(), deps);
        Self {
            net,
            me,
            friend,
            friend2,
            own,
            spy,
            service,
            notes,
            logs,
        }
    }

    /// New, started and settled (the start sequence has run).
    pub async fn started() -> Self {
        let rig = Self::new();
        rig.service.start();
        settle().await;
        rig
    }

    /// A peer's daemon as the sidecar there would set it up: both topics registered and a live
    /// subscription. Returns its events.
    pub async fn listen(&self, node: &FakeNode) -> super::Events {
        for registration in REGISTRATIONS {
            let roles = registration.roles.iter().map(|r| Role::new(*r)).collect();
            let spec = TopicSpec {
                topic: registration.topic.to_owned(),
                roles,
            };
            node.set_topic(spec).await.expect("set_topic");
        }
        node.subscribe(&[TOPIC_FRIENDS.to_owned(), TOPIC_OWN.to_owned()])
            .await
            .expect("subscribe")
    }

    /// What `friend.received` told core, as (sender device id, decoded bytes).
    pub fn received(notes: &[Notification]) -> Vec<(String, Vec<u8>)> {
        notes
            .iter()
            .filter_map(|n| match n {
                Notification::Received(r) => Some((
                    r.transport.id.clone(),
                    lapis_p2p_friends::contract::wrapper::from_base64(&r.message).expect("base64"),
                )),
                _ => None,
            })
            .collect()
    }

    pub fn seen(notes: &[Notification]) -> Vec<(String, bool, Option<u64>)> {
        notes
            .iter()
            .filter_map(|n| match n {
                Notification::PeerSeen(p) => {
                    Some((p.transport.id.clone(), p.online, p.last_seen_at_ms))
                }
                _ => None,
            })
            .collect()
    }

    /// Everything the service has told core so far.
    pub fn drain(&mut self) -> Vec<Notification> {
        let mut out = Vec::new();
        while let Ok(n) = self.notes.try_recv() {
            out.push(n);
        }
        out
    }

    pub fn log_lines(&self) -> Vec<String> {
        self.logs.lock().unwrap().clone()
    }
}

pub fn transport(node: &FakeNode) -> TransportId {
    TransportId::p2p(node.id())
}

pub fn params(to: &[&FakeNode], message: &[u8], ttl: Option<u64>) -> SendParams {
    SendParams {
        user_id: "user".into(),
        transport_ids: to.iter().map(|n| transport(n)).collect(),
        message: to_base64(message),
        ttl_seconds: ttl,
    }
}
