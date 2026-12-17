//! Shared helpers of the fake-network tests (paused time only).
#![allow(dead_code)]

pub mod fixture;
pub mod host;
pub mod rig;
pub mod scripted_daemon;
pub mod sends;
pub mod setup;
pub mod spy;

use lapis_p2p_friends::channel::{
    AppChannel, ChannelEvent, Incoming, PeerId, Role, SendMode, TopicSpec,
};
use lapis_p2p_friends::fake::{FakeNet, FakeNode};
use serde_json::{json, Value};
use tokio::sync::mpsc::UnboundedReceiver;

pub const TOPIC: &str = "t.one";

pub type Events = UnboundedReceiver<ChannelEvent>;

pub fn pid(text: &str) -> PeerId {
    PeerId::parse(text).expect("valid device id")
}

pub fn spec(topic: &str, roles: &[Role]) -> TopicSpec {
    TopicSpec {
        topic: topic.to_owned(),
        roles: roles.to_vec(),
    }
}

/// Three devices in one world; `a` and `b` are paired as restricted contacts.
pub struct Trio {
    pub net: FakeNet,
    pub a: FakeNode,
    pub b: FakeNode,
    pub c: FakeNode,
}

impl Trio {
    pub fn new() -> Self {
        let net = FakeNet::new();
        let a = net.add_node("AAAA-0001");
        let b = net.add_node("BBBB-0002");
        let c = net.add_node("CCCC-0003");
        net.pair(&a, &b);
        Self { net, a, b, c }
    }

    /// `b` accepts `topic` from restricted peers and listens on it; returns its events.
    pub async fn b_listens(&self) -> Events {
        open(&self.b, TOPIC, &[Role::restricted()]).await;
        listen(&self.b, &[TOPIC]).await
    }
}

pub async fn open(node: &FakeNode, topic: &str, roles: &[Role]) {
    node.set_topic(spec(topic, roles)).await.expect("set_topic");
}

pub async fn listen(node: &FakeNode, topics: &[&str]) -> Events {
    let topics: Vec<String> = topics.iter().map(|t| (*t).to_owned()).collect();
    node.subscribe(&topics).await.expect("subscribe")
}

/// A send that does not wait for a connection.
pub fn now() -> SendMode {
    SendMode::direct().with_connect_timeout(0)
}

pub fn queued(ttl: Option<u64>) -> SendMode {
    SendMode::queued(ttl).with_connect_timeout(0)
}

pub fn payload(text: &str) -> Value {
    json!({ "v": 1, "m": text })
}

/// Lets spawned fake tasks run.
pub async fn settle() {
    for _ in 0..8 {
        tokio::task::yield_now().await;
    }
}

pub async fn advance(seconds: u64) {
    tokio::time::advance(std::time::Duration::from_secs(seconds)).await;
    settle().await;
}

pub fn drain(rx: &mut Events) -> Vec<ChannelEvent> {
    let mut out = Vec::new();
    while let Ok(event) = rx.try_recv() {
        out.push(event);
    }
    out
}

pub fn messages(events: &[ChannelEvent]) -> Vec<Incoming> {
    events
        .iter()
        .filter_map(|e| match e {
            ChannelEvent::Message(m) => Some(m.clone()),
            _ => None,
        })
        .collect()
}
