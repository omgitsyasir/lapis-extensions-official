//! Test support: a scripted [`Backend`] and the fixture replay over the in-process wire.

#![allow(dead_code)]

pub mod fixture;

use std::collections::VecDeque;
use std::sync::Arc;

use lapis_p2p_sync::{Backend, LogFn, Outgoing, Reply, Request, RpcError};
use serde_json::Value;

pub const RID: &str = "3c1d0000-0000-4000-8000-000000000001";

/// Stands for the request's token in scripted outputs.
pub const ME: u64 = 0;

/// A backend that must receive the scripted requests in order and answers with the scripted
/// outputs (`ME` replaced by the request's token). `Initialize` needs no script entry.
#[derive(Default)]
pub struct ScriptedBackend {
    pub script: VecDeque<(Request, Vec<Outgoing>)>,
    /// Sent from the next `tick`.
    pub queued: Vec<Outgoing>,
    pub received: Vec<(u64, Request)>,
    pub cancelled: Vec<u64>,
    pub shut: bool,
}

impl ScriptedBackend {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn expect(mut self, req: Request, out: Vec<Outgoing>) -> Self {
        self.script.push_back((req, out));
        self
    }

    pub fn last_token(&self) -> u64 {
        self.received.last().map_or(0, |(t, _)| *t)
    }
}

fn retoken(o: Outgoing, token: u64) -> Outgoing {
    let t = |x: u64| if x == ME { token } else { x };
    match o {
        Outgoing::Response(x, r) => Outgoing::Response(t(x), r),
        Outgoing::Progress(x, d, total) => Outgoing::Progress(t(x), d, total),
        other => other,
    }
}

impl Backend for ScriptedBackend {
    fn call(&mut self, request: u64, req: Request) -> Vec<Outgoing> {
        self.received.push((request, req.clone()));
        if matches!(req, Request::Initialize { .. }) {
            return Vec::new();
        }
        let (want, out) = self
            .script
            .pop_front()
            .unwrap_or_else(|| panic!("unscripted request {req:?}"));
        assert_eq!(req, want, "decoded request");
        out.into_iter().map(|o| retoken(o, request)).collect()
    }

    fn cancel(&mut self, request: u64) {
        self.cancelled.push(request);
    }

    fn tick(&mut self) -> Vec<Outgoing> {
        std::mem::take(&mut self.queued)
    }

    fn shutdown(&mut self) {
        self.shut = true;
    }
}

pub fn ok(v: Value) -> Vec<Outgoing> {
    vec![Outgoing::Response(ME, Ok(Reply::Value(v)))]
}

pub fn fail(e: RpcError) -> Vec<Outgoing> {
    vec![Outgoing::Response(ME, Err(e))]
}

pub fn quiet() -> LogFn {
    Arc::new(|_: &str| {})
}

/// Parses output lines; each must be one JSON-RPC 2.0 object.
pub fn parsed(lines: &[String]) -> Vec<Value> {
    lines
        .iter()
        .map(|l| {
            assert!(!l.contains('\n'), "{l}");
            let v: Value = serde_json::from_str(l).unwrap();
            assert_eq!(v["jsonrpc"], "2.0", "{l}");
            v
        })
        .collect()
}

/// The `initialize` line core sends.
pub fn initialize_line() -> String {
    serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": 1, "kind": "Remote", "deviceId": "9e2a0000-0000-4000-8000-000000000001",
        "engineVersion": "0.1.0-beta.9", "remoteIds": [RID], "hostParams": {}}})
    .to_string()
}
