//! An in-process mesh of fake lapis-p2p daemons for the device-group tests.
//!
//! Each [`FakeNode`] implements `Daemon` directly and hands out a `Receiver<DaemonInput>`
//! for its events; it can also be served over loopback TCP (see `wire.rs`) so the real
//! `daemon::events::open` and `DaemonClient` are exercised. Params are decoded strictly
//! (unknown members are -32602, unknown methods -32601) and every call is logged per device.

pub mod config;
pub mod peers;
pub mod tcp;
pub mod transfer;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard};

use lapis_p2p::daemon::{Daemon, DaemonInput, Event, RpcError};
use serde_json::{json, Value};

use super::wire::{send, Writer};

/// One fake daemon.
pub struct Dev {
    pub id: String,
    pub config: Value,
    pub sinks: Vec<Sender<DaemonInput>>,
    pub tcp: Vec<(Writer, Vec<String>)>,
    pub transfers: Vec<Value>,
    pub calls: Vec<(String, Value)>,
    pub pull_log: Vec<String>,
    pub hold: bool,
    /// The next `v1.peers.list` fails (then the switch resets).
    pub fail_list: bool,
    pub seq: u64,
    /// Where pushes land when `transfer.directory` is unset (the daemon's `received`).
    pub default_recv: std::path::PathBuf,
}

#[derive(Default)]
pub struct MeshState {
    pub devs: BTreeMap<String, Dev>,
    /// Connected pairs, smaller id first.
    pub links: BTreeSet<(String, String)>,
    pub next: u64,
}

pub type Res = Result<Value, RpcError>;

pub fn err(code: i64, message: impl Into<String>) -> RpcError {
    RpcError::Rpc {
        code,
        message: message.into(),
    }
}

/// Fails unless `params` is an object whose members are all in `allowed`.
pub fn strict(params: &Value, allowed: &[&str]) -> Result<(), RpcError> {
    let Some(map) = params.as_object() else {
        return Err(err(-32602, "params must be an object"));
    };
    match map.keys().find(|k| !allowed.contains(&k.as_str())) {
        Some(k) => Err(err(-32602, format!("unknown param {k:?}"))),
        None => Ok(()),
    }
}

pub fn text<'a>(params: &'a Value, key: &str) -> Result<&'a str, RpcError> {
    params[key]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| err(-32602, format!("missing {key}")))
}

fn pair_key(a: &str, b: &str) -> (String, String) {
    if a < b {
        (a.to_owned(), b.to_owned())
    } else {
        (b.to_owned(), a.to_owned())
    }
}

fn matches(patterns: &[String], kind: &str) -> bool {
    patterns.iter().any(|p| match p.strip_suffix(".*") {
        Some(prefix) => kind.starts_with(prefix) && kind[prefix.len()..].starts_with('.'),
        None => p == kind,
    })
}

impl MeshState {
    pub fn dev(&mut self, id: &str) -> &mut Dev {
        self.devs.get_mut(id).expect("unknown fake device")
    }

    pub fn linked(&self, a: &str, b: &str) -> bool {
        self.links.contains(&pair_key(a, b))
    }

    /// The role `a` gives `b`, if `a` trusts `b`.
    pub fn role(&self, a: &str, b: &str) -> Option<String> {
        let peers = self.devs.get(a)?.config["peers"].as_array()?;
        let p = peers.iter().find(|p| p["deviceId"] == b)?;
        Some(p["role"].as_str().unwrap_or("restricted").to_owned())
    }

    pub fn next_id(&mut self, prefix: &str) -> String {
        self.next += 1;
        format!("{prefix}-{}", self.next)
    }

    /// Delivers `v1.event` to the device's in-process and TCP subscribers.
    pub fn emit(&mut self, to: &str, kind: &str, data: Value) {
        let dev = self.dev(to);
        dev.seq += 1;
        let message = json!({"jsonrpc":"2.0","method":"v1.event","params":{
            "seq": dev.seq, "time": "2026-01-01T00:00:00Z", "type": kind, "data": data}});
        let event = Event::from_message(&message).expect("event shape");
        dev.sinks
            .retain(|s| s.send(DaemonInput::Event(event.clone())).is_ok());
        for (writer, patterns) in &dev.tcp {
            if matches(patterns, kind) {
                send(writer, &message);
            }
        }
    }

    pub fn set_link(&mut self, a: &str, b: &str, connected: bool) {
        let key = pair_key(a, b);
        let changed = if connected {
            self.links.insert(key)
        } else {
            self.links.remove(&key)
        };
        if !changed {
            return;
        }
        for (me, other) in [(a, b), (b, a)] {
            if self.role(me, other).is_none() {
                continue;
            }
            if connected {
                self.emit(
                    me,
                    "peer.connected",
                    json!({"deviceId": other, "state": "connected-lan", "transport": "quic"}),
                );
            } else {
                self.emit(
                    me,
                    "peer.disconnected",
                    json!({"deviceId": other, "reason": "test"}),
                );
            }
        }
    }

    fn dispatch(&mut self, caller: &str, method: &str, params: &Value) -> Res {
        self.dev(caller)
            .calls
            .push((method.to_owned(), params.clone()));
        match method {
            "v1.status" => {
                strict(params, &[])?;
                Ok(json!({"deviceId": caller}))
            }
            m if m.starts_with("v1.config.") => config::handle(self, caller, m, params),
            m if m.starts_with("v1.transfer.") => transfer::handle(self, caller, m, params),
            m if m.starts_with("v1.peer") => peers::handle(self, caller, m, params),
            other => Err(err(-32601, format!("method not found: {other}"))),
        }
    }
}

/// The whole mesh.
#[derive(Clone, Default)]
pub struct Mesh(pub Arc<Mutex<MeshState>>);

impl Mesh {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn lock(&self) -> MutexGuard<'_, MeshState> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Adds a device whose `transfer.directory` is `recv_dir`.
    pub fn add_device(&self, id: &str, recv_dir: &Path) -> FakeNode {
        let (recv, default_recv) = (recv_dir.to_str().unwrap(), recv_dir.join("received"));
        let dev = Dev {
            id: id.to_owned(),
            config: json!({"shares": [], "peers": [], "transfer": {"directory": recv}}),
            sinks: vec![],
            tcp: vec![],
            transfers: vec![],
            calls: vec![],
            pull_log: vec![],
            hold: false,
            fail_list: false,
            seq: 0,
            default_recv,
        };
        self.lock().devs.insert(id.to_owned(), dev);
        FakeNode {
            mesh: self.clone(),
            id: id.to_owned(),
        }
    }

    pub fn link(&self, a: &str, b: &str, connected: bool) {
        self.lock().set_link(a, b, connected);
    }

    /// Test shortcut: `a` trusts `b` with `role` (as if they had paired).
    pub fn trust(&self, a: &str, b: &str, role: &str) {
        peers::upsert(&mut self.lock(), a, b, "", role);
    }

    /// Test shortcut: `a` forgets `b` (as after `v1.peers.remove` on `a`).
    pub fn untrust(&self, a: &str, b: &str) {
        let mut st = self.lock();
        let peers = st.dev(a).config["peers"].as_array_mut().expect("peers");
        peers.retain(|p| p["deviceId"] != b);
    }

    /// Makes the next `v1.peers.list` of `id` fail.
    pub fn fail_next_list(&self, id: &str) {
        self.lock().dev(id).fail_list = true;
    }

    pub fn calls(&self, id: &str) -> Vec<(String, Value)> {
        self.lock().dev(id).calls.clone()
    }

    /// The params of every call of `method` by `id`.
    pub fn calls_of(&self, id: &str, method: &str) -> Vec<Value> {
        self.calls(id)
            .into_iter()
            .filter(|(m, _)| m == method)
            .map(|(_, p)| p)
            .collect()
    }

    pub fn pull_log(&self, id: &str) -> Vec<String> {
        self.lock().dev(id).pull_log.clone()
    }

    /// While set, pulls from `id` stay `requested` with no events.
    pub fn hold_pulls(&self, id: &str, hold: bool) {
        self.lock().dev(id).hold = hold;
    }

    pub fn config(&self, id: &str) -> Value {
        self.lock().dev(id).config.clone()
    }

    pub fn set_config(&self, id: &str, config: Value) {
        self.lock().dev(id).config = config;
    }
}

/// One device's daemon.
#[derive(Clone)]
pub struct FakeNode {
    pub mesh: Mesh,
    pub id: String,
}

impl Daemon for FakeNode {
    fn call(&self, method: &str, params: Value) -> Res {
        self.mesh.lock().dispatch(&self.id, method, &params)
    }
}

impl FakeNode {
    /// A new receiver of this device's events.
    pub fn events(&self) -> Receiver<DaemonInput> {
        let (tx, rx) = channel();
        self.mesh.lock().dev(&self.id).sinks.push(tx);
        rx
    }
}
