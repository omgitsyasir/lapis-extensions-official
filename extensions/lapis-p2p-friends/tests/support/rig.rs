//! The service rig: a fake world with the sidecar's own daemon (`me`), a restricted friend, a
//! second friend and an own device, plus a spy (`spy.rs`) around the channel the service sees.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use lapis_p2p_friends::channel::{AppChannel, Role, TopicSpec};
use lapis_p2p_friends::contract::forget::{Cause, ForgetPeerParams};
use lapis_p2p_friends::contract::send::{Scope, SendParams};
use lapis_p2p_friends::contract::topics::{REGISTRATIONS, TOPIC_FRIENDS, TOPIC_OWN};
use lapis_p2p_friends::contract::wrapper::to_base64;
use lapis_p2p_friends::contract::TransportId;
use lapis_p2p_friends::fake::{FakeNet, FakeNode};
use lapis_p2p_friends::service::{Deps, Notification, Service};
use tokio::sync::mpsc::Receiver;

use super::settle;
use super::spy::Spy;

pub type TestService = Service<Spy, FakeNode>;

/// What the service is built with.
#[derive(Clone)]
pub struct Options {
    pub queue: usize,
    pub state_dir: Option<PathBuf>,
    pub max_deferred: usize,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            queue: Deps::DEFAULT_QUEUE,
            state_dir: None,
            max_deferred: Deps::DEFAULT_MAX_DEFERRED,
        }
    }
}

fn build(
    spy: &Spy,
    me: &FakeNode,
    logs: &Arc<Mutex<Vec<String>>>,
    options: &Options,
) -> (TestService, Receiver<Notification>) {
    let sink = logs.clone();
    let mut deps = Deps::new(Arc::new(move |line| {
        sink.lock().unwrap().push(line.to_owned())
    }));
    deps.queue = options.queue;
    deps.state_dir = options.state_dir.clone();
    deps.max_deferred = options.max_deferred;
    Service::new(spy.clone(), me.clone(), deps)
}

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
    options: Options,
}

impl Rig {
    /// The world and the service, not started. `friend` and `own` are paired with `me`
    /// (`own` as a full device on both sides); `friend2` is a stranger.
    pub fn new() -> Self {
        Self::with(Options::default())
    }

    pub fn with_queue(queue: usize) -> Self {
        Self::with(Options {
            queue,
            ..Options::default()
        })
    }

    pub fn with(options: Options) -> Self {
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
        let (service, notes) = build(&spy, &me, &logs, &options);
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
            options,
        }
    }

    /// The sidecar process starts again (same daemon, same data directory), then settles.
    pub async fn restart(&mut self) {
        self.service.stop().await;
        let (service, notes) = build(&self.spy, &self.me, &self.logs, &self.options);
        self.service = service;
        self.notes = notes;
        self.service.start();
        settle().await;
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

    /// Waits (in virtual time) for `n` `friend.peerSeen`, skipping other notifications.
    pub async fn wait_seen(&mut self, n: usize) -> Vec<(String, bool)> {
        let mut out = Vec::new();
        for _ in 0..200_000 {
            while let Ok(note) = self.notes.try_recv() {
                let seen = Self::seen(&[note]);
                out.extend(seen.into_iter().map(|(id, online, _)| (id, online)));
            }
            if out.len() >= n {
                return out;
            }
            tokio::time::sleep(std::time::Duration::from_millis(1)).await;
        }
        panic!("waited for {n} peerSeen, got {out:?}");
    }

    pub fn log_lines(&self) -> Vec<String> {
        self.logs.lock().unwrap().clone()
    }
}

/// Makes every write of the store in `dir` fail: its temp directory becomes a file.
pub fn store_broken(dir: &Path) {
    let tmp = dir.join("friends").join("tmp");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(dir.join("friends")).unwrap();
    std::fs::write(tmp, b"").unwrap();
}

/// Undoes [`store_broken`].
pub fn store_fixed(dir: &Path) {
    let tmp = dir.join("friends").join("tmp");
    std::fs::remove_file(&tmp).unwrap();
    std::fs::create_dir(tmp).unwrap();
}

pub fn transport(node: &FakeNode) -> TransportId {
    TransportId::p2p(node.id())
}

/// A forget without a cause, which is a block.
pub fn forget(node: &FakeNode) -> ForgetPeerParams {
    ForgetPeerParams {
        transport: transport(node),
        cause: Cause::default(),
    }
}

/// A friend removal: it waits for the queued messages.
pub fn forget_remove(node: &FakeNode) -> ForgetPeerParams {
    ForgetPeerParams {
        cause: Cause::Remove,
        ..forget(node)
    }
}

pub fn params(to: &[&FakeNode], message: &[u8], ttl: Option<u64>) -> SendParams {
    params_scoped(to, message, ttl, Scope::Friend)
}

pub fn params_scoped(
    to: &[&FakeNode],
    message: &[u8],
    ttl: Option<u64>,
    scope: Scope,
) -> SendParams {
    SendParams {
        user_id: "user".into(),
        transport_ids: to.iter().map(|n| transport(n)).collect(),
        message: to_base64(message),
        scope,
        ttl_seconds: ttl,
    }
}
