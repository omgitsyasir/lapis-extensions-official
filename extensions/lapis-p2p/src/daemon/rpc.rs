//! JSON-RPC over two control connections.
//!
//! A pipe opened with `std::fs` is a synchronous handle on Windows, so a pending read blocks
//! a write on the same handle. Requests therefore go over one connection (owned by a worker
//! thread that writes, then reads until the response) and events over another.

use std::io::{BufRead, Read, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::thread;
use std::time::Duration;

use serde_json::{json, Value};

use super::conn::{Conn, Connector};
use super::info::DaemonInfo;
use super::types::Event;
use crate::clock::Timing;
use crate::error::AcquireError;
use crate::session::Input;

/// The longest line read from the daemon (`v1.transfer.list` can be long).
const MAX_LINE: u64 = 8 * 1024 * 1024;

/// A failed daemon call.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RpcError {
    #[error("daemon error {code}: {message}")]
    Rpc { code: i64, message: String },
    #[error("daemon unavailable: {0}")]
    Unavailable(String),
}

/// Calls into the daemon.
pub trait Daemon {
    fn call(&self, method: &str, params: Value) -> Result<Value, RpcError>;

    /// [`Daemon::call`] that also gives `error.data.reason` of a failed call (lapis-p2p v0.2.0).
    fn call_reasoned(&self, method: &str, params: Value) -> Result<Value, Failure> {
        self.call(method, params).map_err(|e| (e, None))
    }
}

/// A failed call with its `error.data.reason`, when the daemon sent one.
pub type Failure = (RpcError, Option<String>);

type Reply = Sender<Result<Value, Failure>>;
type Request = (u64, String, Value, Reply);

/// The request connection.
pub struct DaemonClient {
    requests: Sender<Request>,
    next_id: AtomicU64,
    timeout: Duration,
}

impl Daemon for DaemonClient {
    fn call(&self, method: &str, params: Value) -> Result<Value, RpcError> {
        self.call_reasoned(method, params).map_err(|(e, _)| e)
    }

    fn call_reasoned(&self, method: &str, params: Value) -> Result<Value, Failure> {
        let unavailable = |m: String| (RpcError::Unavailable(m), None);
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (reply, answer) = channel();
        self.requests
            .send((id, method.to_owned(), params, reply))
            .map_err(|_| unavailable("request connection closed".to_owned()))?;
        match answer.recv_timeout(self.timeout) {
            Ok(result) => result,
            Err(_) => Err(unavailable(format!("{method} timed out"))),
        }
    }
}

/// Reads one line of at most `cap` bytes; `None` at end of stream.
fn read_line(reader: &mut dyn BufRead, cap: u64) -> std::io::Result<Option<Vec<u8>>> {
    let mut line = Vec::new();
    let n = (&mut *reader).take(cap + 1).read_until(b'\n', &mut line)?;
    if n == 0 {
        return Ok(None);
    }
    if line.len() as u64 > cap {
        return Err(std::io::Error::other("daemon line too long"));
    }
    Ok(Some(line))
}

fn read_message(reader: &mut dyn BufRead) -> std::io::Result<Option<Value>> {
    loop {
        let Some(line) = read_line(reader, MAX_LINE)? else {
            return Ok(None);
        };
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        return serde_json::from_slice(&line)
            .map(Some)
            .map_err(|e| std::io::Error::other(format!("daemon sent invalid JSON: {e}")));
    }
}

fn response_result(message: &Value) -> Result<Value, RpcError> {
    if let Some(error) = message.get("error") {
        return Err(RpcError::Rpc {
            code: error.get("code").and_then(Value::as_i64).unwrap_or(0),
            message: error
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
        });
    }
    Ok(message.get("result").cloned().unwrap_or(Value::Null))
}

fn exchange(conn: &mut Conn, id: u64, method: &str, params: &Value) -> Result<Value, Failure> {
    let unavailable = |e: std::io::Error| (RpcError::Unavailable(e.to_string()), None);
    let request = json!({"jsonrpc":"2.0","id":id,"method":method,"params":params});
    let mut text = request.to_string();
    text.push('\n');
    conn.writer
        .write_all(text.as_bytes())
        .map_err(unavailable)?;
    conn.writer.flush().map_err(unavailable)?;
    loop {
        let message = read_message(&mut *conn.reader)
            .map_err(unavailable)?
            .ok_or_else(|| (RpcError::Unavailable("connection closed".to_owned()), None))?;
        if message.get("id").and_then(Value::as_u64) == Some(id) {
            return response_result(&message).map_err(|e| {
                let reason = message.pointer("/error/data/reason");
                (e, reason.and_then(Value::as_str).map(str::to_owned))
            });
        }
    }
}

fn request_worker(mut conn: Conn, requests: Receiver<Request>) {
    while let Ok((id, method, params, reply)) = requests.recv() {
        let result = exchange(&mut conn, id, &method, &params);
        let failed = matches!(result, Err((RpcError::Unavailable(_), _)));
        let _ = reply.send(result);
        if failed {
            break;
        }
    }
}

/// Receives each event, then `None` once the connection is lost; `false` stops the worker.
pub(crate) type EventSink = Box<dyn FnMut(Option<Event>) -> bool + Send>;

fn events_worker(
    mut conn: Conn,
    params: Value,
    mut sink: EventSink,
    subscribed: Sender<Result<(), String>>,
) {
    let request = json!({"jsonrpc":"2.0","id":1,"method":"v1.events.subscribe","params":params});
    let mut text = request.to_string();
    text.push('\n');
    if let Err(e) = conn
        .writer
        .write_all(text.as_bytes())
        .and_then(|()| conn.writer.flush())
    {
        let _ = subscribed.send(Err(e.to_string()));
        return;
    }
    let mut answered = false;
    loop {
        match read_message(&mut *conn.reader) {
            Ok(Some(message)) => {
                if let Some(event) = Event::from_message(&message) {
                    if !sink(Some(event)) {
                        return;
                    }
                } else if !answered && message.get("id").and_then(Value::as_u64) == Some(1) {
                    answered = true;
                    let outcome = response_result(&message)
                        .map(|_| ())
                        .map_err(|e| e.to_string());
                    if subscribed.send(outcome).is_err() {
                        return;
                    }
                }
            }
            Ok(None) | Err(_) => {
                if !answered {
                    let _ = subscribed.send(Err("events connection closed".to_owned()));
                }
                sink(None);
                return;
            }
        }
    }
}

/// Starts the events worker on `conn`; the receiver gets the subscribe outcome.
pub(crate) fn spawn_events(
    conn: Conn,
    params: Value,
    sink: EventSink,
) -> Receiver<Result<(), String>> {
    let (subscribed, subscribed_rx) = channel();
    thread::spawn(move || events_worker(conn, params, sink, subscribed));
    subscribed_rx
}

/// Starts the request worker on `conn`.
pub(crate) fn spawn_requests(conn: Conn, timeout: Duration) -> DaemonClient {
    let (requests, request_rx) = channel();
    thread::spawn(move || request_worker(conn, request_rx));
    DaemonClient {
        requests,
        next_id: AtomicU64::new(1),
        timeout,
    }
}

/// Opens both connections, subscribes, and checks the daemon is the one `daemon.json` names.
pub fn connect(
    info: &DaemonInfo,
    connector: &dyn Connector,
    timing: &Timing,
    inputs: Sender<Input>,
) -> Result<DaemonClient, AcquireError> {
    let open = || {
        connector.connect(&info.control_address).map_err(|e| {
            AcquireError::daemon_unavailable(format!("cannot connect to the daemon: {e}"))
        })
    };
    let request_conn = open()?;
    let events_conn = open()?;

    let types = vec!["transfer.*".to_owned(), "events.dropped".to_owned()];
    let sink: EventSink = Box::new(move |event| match event {
        Some(event) => inputs.send(Input::Event(event)).is_ok(),
        None => {
            let _ = inputs.send(Input::DaemonLost);
            false
        }
    });
    let subscribed_rx = spawn_events(events_conn, json!({ "types": types }), sink);

    match subscribed_rx.recv_timeout(timing.rpc_timeout) {
        Ok(Ok(())) => {}
        Ok(Err(m)) => {
            return Err(AcquireError::daemon_unavailable(format!(
                "subscribe failed: {m}"
            )))
        }
        Err(_) => return Err(AcquireError::daemon_unavailable("subscribe timed out")),
    }
    let client = spawn_requests(request_conn, timing.rpc_timeout);
    let status = client
        .call("v1.status", json!({}))
        .map_err(|e| AcquireError::daemon_unavailable(e.to_string()))?;
    if status.get("deviceId").and_then(Value::as_str) != Some(info.device_id.as_str()) {
        return Err(AcquireError::daemon_unavailable(
            "the daemon is a different device than daemon.json names",
        ));
    }
    Ok(client)
}
