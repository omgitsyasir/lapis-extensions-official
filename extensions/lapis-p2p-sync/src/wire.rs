//! The `Remote` sidecar wire (lapis-sync.md section 6, protocol v1): JSON-RPC 2.0 over stdin
//! and stdout, one object per line, on one thread. Requests are decoded into
//! [`Request`](crate::Request)s for the [`Backend`]; a parked `getBlob` is answered later from
//! `tick`. `$/cancel`, `shutdown` and `hostParamsChanged` are notifications from the engine;
//! `remoteChanged`, `statusChanged`, `progress` and `log` go the other way. Params, host
//! params and op text are never logged.

use std::collections::HashMap;
use std::io::Write;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use serde_json::value::RawValue;
use serde_json::{json, Map, Value};

use crate::backend::{Backend, Outgoing, Reply};
use crate::error::RpcError;

pub mod frame;
mod setup;
pub mod status;
pub mod sync;

use frame::{Incoming, Line, MAX_OUT_LINE};

/// The methods this sidecar answers, engine to sidecar. `authorize`, `unlock`, `lock` and
/// `compact` are not among them: they answer -32601.
pub(crate) const METHODS: &[&str] = &[
    "initialize",
    "configure",
    "forget",
    "test",
    "status",
    "pushOps",
    "pullOps",
    "hasBlobs",
    "putBlob",
    "getBlob",
    "x.members",
];
/// The notifications the engine sends.
pub(crate) const NOTIFICATIONS_IN: &[&str] = &["$/cancel", "shutdown", "hostParamsChanged"];

pub(crate) const SERVER_ERROR: i64 = -32000;
pub(crate) const METHOD_NOT_FOUND: i64 = -32601;
pub(crate) const INVALID_PARAMS: i64 = -32602;

/// The protocol version `initialize` answers.
pub const PROTOCOL_VERSION: u32 = 1;

/// Where diagnostics go (stderr in the binary).
pub type LogFn = Arc<dyn Fn(&str) + Send + Sync>;

#[derive(Deserialize)]
struct CancelParams {
    id: Value,
}

/// The wire state for one engine connection; every method returns the lines to write.
pub struct Server<'a> {
    backend: &'a mut dyn Backend,
    log: LogFn,
    initialized: bool,
    closed: bool,
    next_token: u64,
    /// Requests not answered yet: token to JSON id.
    pending: HashMap<u64, Value>,
}

impl<'a> Server<'a> {
    pub fn new(backend: &'a mut dyn Backend, log: LogFn) -> Self {
        Self {
            backend,
            log,
            initialized: false,
            closed: false,
            next_token: 1,
            pending: HashMap::new(),
        }
    }

    /// Whether `shutdown` arrived.
    pub fn closed(&self) -> bool {
        self.closed
    }

    /// Handles one input line (without its newline).
    pub fn handle_line(&mut self, line: &[u8]) -> Vec<String> {
        if self.closed || line.iter().all(u8::is_ascii_whitespace) {
            return Vec::new();
        }
        let Ok(msg) = serde_json::from_slice::<Incoming>(line) else {
            (self.log)("skipped a line that is not a JSON-RPC object");
            return Vec::new();
        };
        let Some(method) = msg.method else {
            (self.log)("skipped a message without a method");
            return Vec::new();
        };
        let params = msg.params.as_deref().map_or("{}", RawValue::get);
        match msg.id {
            Some(id) => self.request(id, &method, params),
            None => {
                self.notification(&method, params);
                Vec::new()
            }
        }
    }

    fn request(&mut self, id: Value, method: &str, params: &str) -> Vec<String> {
        if !METHODS.contains(&method) {
            return vec![self.respond(&id, Err(RpcError::method_not_found()))];
        }
        if !self.initialized && method != "initialize" {
            let e = RpcError::bad_request("initialize comes first");
            return vec![self.respond(&id, Err(e))];
        }
        let req = match setup::decode(method, params).or_else(|| sync::decode(method, params)) {
            Some(Ok(req)) => req,
            Some(Err(e)) => return vec![self.respond(&id, Err(e))],
            None => return vec![self.respond(&id, Err(RpcError::method_not_found()))],
        };
        let token = self.next_token;
        self.next_token += 1;
        if method == "initialize" {
            // The wire answers; any backend response for the token is dropped.
            self.initialized = true;
            let out = self.backend.call(token, req);
            let mut lines = self.render(out);
            let result = json!({ "protocolVersion": PROTOCOL_VERSION });
            lines.insert(0, self.respond(&id, Ok(result.into())));
            return lines;
        }
        self.pending.insert(token, id);
        let out = self.backend.call(token, req);
        self.render(out)
    }

    fn notification(&mut self, method: &str, params: &str) {
        if !NOTIFICATIONS_IN.contains(&method) {
            // Unknown notifications are ignored.
            return;
        }
        match method {
            "$/cancel" => {
                let Ok(c) = serde_json::from_str::<CancelParams>(params) else {
                    return;
                };
                let token = self
                    .pending
                    .iter()
                    .find(|(_, id)| **id == c.id)
                    .map(|(t, _)| *t);
                if let Some(token) = token {
                    self.pending.remove(&token);
                    self.backend.cancel(token);
                }
            }
            "shutdown" => {
                self.closed = true;
                self.backend.shutdown();
            }
            // `hostParamsChanged`: host params are not used by this remote; never stored or
            // logged.
            _ => {}
        }
    }

    /// Background work; nothing before `initialize` or after `shutdown`.
    pub fn tick(&mut self) -> Vec<String> {
        if self.closed || !self.initialized {
            return Vec::new();
        }
        let out = self.backend.tick();
        self.render(out)
    }

    fn render(&mut self, out: Vec<Outgoing>) -> Vec<String> {
        let mut lines = Vec::new();
        for o in out {
            let line = match o {
                Outgoing::Response(token, result) => self
                    .pending
                    .remove(&token)
                    .map(|id| self.respond(&id, result)),
                Outgoing::RemoteChanged(remote_id) => {
                    self.notify("remoteChanged", json!({ "remoteId": remote_id }))
                }
                Outgoing::StatusChanged(remote_id, status) => {
                    let mut params = Map::new();
                    params.insert("remoteId".into(), json!(remote_id));
                    if let Value::Object(fields) = status {
                        params.extend(fields);
                    }
                    self.notify("statusChanged", Value::Object(params))
                }
                Outgoing::Progress(token, done, total) => {
                    let id = self.pending.get(&token).cloned();
                    id.and_then(|id| {
                        let mut p = json!({"requestId": id, "bytesDone": done});
                        if let Some(total) = total {
                            p["bytesTotal"] = json!(total);
                        }
                        self.notify("progress", p)
                    })
                }
                Outgoing::Log(line) => self.notify("log", json!({ "line": line })),
            };
            lines.extend(line);
        }
        lines
    }

    fn respond(&self, id: &Value, result: Result<Reply, RpcError>) -> String {
        let line = match result {
            Ok(Reply::Value(v)) => json!({"jsonrpc": "2.0", "id": id, "result": v}).to_string(),
            Ok(Reply::Raw(text)) => {
                format!("{{\"jsonrpc\":\"2.0\",\"id\":{id},\"result\":{text}}}")
            }
            Err(e) => json!({"jsonrpc": "2.0", "id": id, "error": e.to_json()}).to_string(),
        };
        if line.len() <= MAX_OUT_LINE {
            return line;
        }
        let e = RpcError::failed("the response is too large");
        json!({"jsonrpc": "2.0", "id": id, "error": e.to_json()}).to_string()
    }

    /// A notification line; one over the line limit is dropped and logged.
    fn notify(&self, method: &str, params: Value) -> Option<String> {
        let line = json!({"jsonrpc": "2.0", "method": method, "params": params}).to_string();
        if line.len() > MAX_OUT_LINE {
            (self.log)(&format!(
                "dropped a {method} notification of {} bytes (over the line limit)",
                line.len()
            ));
            return None;
        }
        Some(line)
    }
}

/// How often `tick` runs while no input arrives.
const TICK: Duration = Duration::from_millis(250);

/// Serves one engine connection until `shutdown` or the end of `input`, writing one line per
/// message to `out`, then shuts the backend down.
pub fn serve(
    input: &Receiver<Line>,
    out: &mut dyn Write,
    backend: &mut dyn Backend,
    log: LogFn,
) -> std::io::Result<()> {
    let mut server = Server::new(backend, log.clone());
    loop {
        match input.recv_timeout(TICK) {
            Ok(Line::Text(text)) => write_lines(out, &server.handle_line(&text))?,
            Ok(Line::TooLong) => log("skipped an incoming line over 64 MiB"),
            Ok(Line::Eof) | Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {}
        }
        if server.closed() {
            break;
        }
        write_lines(out, &server.tick())?;
    }
    if !server.closed() {
        server.backend.shutdown();
    }
    out.flush()
}

fn write_lines(out: &mut dyn Write, lines: &[String]) -> std::io::Result<()> {
    for line in lines {
        out.write_all(line.as_bytes())?;
        out.write_all(b"\n")?;
        out.flush()?;
    }
    Ok(())
}
