//! `HostSim`: core's side of the Service wire over in-memory pipes, in front of `serve()` and
//! the fake network (paused time only).
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use lapis_p2p_friends::channel::{AppChannel, Role, TopicSpec};
use lapis_p2p_friends::contract::topics::{REGISTRATIONS, TOPIC_FRIENDS, TOPIC_OWN};
use lapis_p2p_friends::fake::{FakeNet, FakeNode};
use lapis_p2p_friends::{serve, WireDeps};
use serde_json::{json, Value};
use tokio::io::{duplex, AsyncBufReadExt as _, AsyncWriteExt as _, BufReader, DuplexStream};
use tokio::task::JoinHandle;

use super::spy::Spy;
use super::Events;

pub struct HostSim {
    pub net: FakeNet,
    pub me: FakeNode,
    pub friend: FakeNode,
    pub friend2: FakeNode,
    pub own: FakeNode,
    /// The channel the sidecar sees (records calls; can report last-seen times).
    pub spy: Spy,
    input: Option<DuplexStream>,
    lines: Arc<Mutex<Vec<String>>>,
    logs: Arc<Mutex<Vec<String>>>,
    task: Option<JoinHandle<std::io::Result<()>>>,
    next_id: i64,
    state_dir: Option<PathBuf>,
}

type Lines = Arc<Mutex<Vec<String>>>;

/// `serve()` on new pipes: its input, the lines it writes and its task.
fn run(
    spy: &Spy,
    me: &FakeNode,
    logs: &Lines,
    not_configured: Option<String>,
    state_dir: Option<PathBuf>,
) -> (DuplexStream, Lines, JoinHandle<std::io::Result<()>>) {
    let (host_out, sidecar_in) = duplex(4 * 1024 * 1024);
    let (sidecar_out, host_in) = duplex(4 * 1024 * 1024);
    let sink = logs.clone();
    let deps = WireDeps {
        channel: spy.clone(),
        pairing: me.clone(),
        log: Arc::new(move |line| sink.lock().unwrap().push(line.to_owned())),
        not_configured,
        state_dir,
    };
    let task = tokio::spawn(serve(sidecar_in, sidecar_out, deps));
    let lines: Lines = Arc::default();
    let store = lines.clone();
    tokio::spawn(async move {
        let mut reader = BufReader::new(host_in);
        let mut line = String::new();
        loop {
            line.clear();
            match reader.read_line(&mut line).await {
                Ok(0) | Err(_) => break,
                Ok(_) => store.lock().unwrap().push(line.clone()),
            }
        }
    });
    (host_out, lines, task)
}

/// A world like the service rig's: `friend` (restricted) and `own` (full) paired with `me`,
/// `friend2` a stranger.
fn world() -> (FakeNet, FakeNode, FakeNode, FakeNode, FakeNode) {
    let net = FakeNet::new();
    let me = net.add_node("ME-0001");
    let friend = net.add_node("FRIEND-0002");
    let friend2 = net.add_node("FRIENDTWO-0003");
    let own = net.add_node("OWN-0004");
    net.pair(&me, &friend);
    net.pair(&me, &own);
    net.set_role(&me, &own, Role::full());
    net.set_role(&own, &me, Role::full());
    (net, me, friend, friend2, own)
}

impl HostSim {
    /// `serve()` is running; nothing was sent yet.
    pub fn new() -> Self {
        Self::with(None, None)
    }

    pub fn not_configured(why: &str) -> Self {
        Self::with(Some(why.to_owned()), None)
    }

    pub fn with_state_dir(dir: &Path) -> Self {
        Self::with(None, Some(dir.to_path_buf()))
    }

    /// The sidecar process starts again (same daemon, same data directory) after it has
    /// returned; nothing was sent to it yet.
    pub fn restart(&mut self) {
        assert!(self.task.is_none(), "shut it down first");
        let dir = self.state_dir.clone();
        let (input, lines, task) = run(&self.spy, &self.me, &self.logs, None, dir);
        self.input = Some(input);
        self.lines = lines;
        self.task = Some(task);
    }

    fn with(not_configured: Option<String>, state_dir: Option<PathBuf>) -> Self {
        let (net, me, friend, friend2, own) = world();
        let logs: Lines = Arc::default();
        let spy = Spy::new(me.clone());
        let (input, lines, task) = run(&spy, &me, &logs, not_configured, state_dir.clone());
        Self {
            net,
            me,
            friend,
            friend2,
            own,
            spy,
            input: Some(input),
            lines,
            logs,
            task: Some(task),
            next_id: 1,
            state_dir,
        }
    }

    /// Writes `text` and a newline.
    pub async fn raw(&mut self, text: &str) {
        let input = self.input.as_mut().expect("input is open");
        input.write_all(text.as_bytes()).await.unwrap();
        input.write_all(b"\n").await.unwrap();
        input.flush().await.unwrap();
    }

    pub async fn notify(&mut self, method: &str, params: Value) {
        let msg = json!({"jsonrpc": "2.0", "method": method, "params": params});
        self.raw(&msg.to_string()).await;
    }

    /// Sends a request and returns its id without waiting.
    pub async fn send_request(&mut self, method: &str, params: Value) -> i64 {
        let id = self.next_id;
        self.next_id += 1;
        let msg = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        self.raw(&msg.to_string()).await;
        id
    }

    /// Sends a request and waits for its answer (the whole message).
    pub async fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.send_request(method, params).await;
        self.response(id).await
    }

    /// Waits (in virtual time) until `check` holds over what the sidecar wrote so far.
    pub async fn wait_until(&self, check: impl Fn(&[Value]) -> bool) {
        for _ in 0..200_000 {
            if check(&self.messages()) {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(1)).await;
        }
        panic!(
            "waited for a message that never came: {:#?}",
            self.messages()
        );
    }

    pub async fn response(&self, id: i64) -> Value {
        self.wait_until(|m| m.iter().any(|v| v["id"] == id)).await;
        self.messages().into_iter().find(|v| v["id"] == id).unwrap()
    }

    /// The first `initialize` of a Service host (core's fixture shape).
    pub async fn init(&mut self) -> Value {
        let params = json!({
            "protocolVersion": 1, "kind": "Service", "deviceId": "dev",
            "engineVersion": "0.1.0-beta.11", "hostParams": {}
        });
        self.request("initialize", params).await
    }

    /// Everything the sidecar wrote, parsed, in order.
    pub fn messages(&self) -> Vec<Value> {
        self.lines()
            .iter()
            .map(|l| serde_json::from_str(l).expect("every line is JSON"))
            .collect()
    }

    /// The raw lines, with their terminator.
    pub fn lines(&self) -> Vec<String> {
        self.lines.lock().unwrap().clone()
    }

    pub fn notifications(&self, method: &str) -> Vec<Value> {
        self.messages()
            .into_iter()
            .filter(|m| m.get("id").is_none() && m["method"] == method)
            .map(|m| m["params"].clone())
            .collect()
    }

    pub fn log_lines(&self) -> Vec<String> {
        self.logs.lock().unwrap().clone()
    }

    /// Lets everything that can run, run.
    pub async fn settle(&self) {
        for _ in 0..16 {
            tokio::task::yield_now().await;
        }
    }

    /// `shutdown`, then waits for `serve()` to return.
    pub async fn shutdown(&mut self) -> std::io::Result<()> {
        self.notify("shutdown", json!(null)).await;
        self.task.take().expect("running").await.unwrap()
    }

    /// Closes the input and waits for `serve()` to return.
    pub async fn close_input(&mut self) -> std::io::Result<()> {
        self.input = None;
        self.task.take().expect("running").await.unwrap()
    }
}

impl HostSim {
    /// Initializes and waits until the sidecar has started its session with app messages.
    pub async fn started(&mut self) {
        self.init().await;
        self.wait_until(|m| {
            m.iter().any(|v| {
                v["method"] == "statusChanged" && v["params"]["appMessages"] == "available"
            })
        })
        .await;
        self.settle().await;
    }

    /// A peer's daemon as the sidecar there would set it up: both topics and a subscription.
    pub async fn listen(&self, node: &FakeNode) -> Events {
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
}

/// The friend-scope `friend.send` params for `to` (device ids), `message` as padded base64.
pub fn send_params(to: &[&str], message: &str, ttl: Option<u64>) -> Value {
    let transports: Vec<Value> = to
        .iter()
        .map(|id| json!({"kind": "p2p", "id": id}))
        .collect();
    let mut params = json!({
        "userId": "u1", "transportIds": transports, "message": message, "scope": "friend"
    });
    if let Some(ttl) = ttl {
        params["ttlSeconds"] = json!(ttl);
    }
    params
}

impl HostSim {
    /// Waits until `serve()` has returned (after `shutdown` or the end of input).
    pub async fn closed(&mut self) {
        self.task.take().expect("running").await.unwrap().unwrap();
    }
}
