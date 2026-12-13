//! An in-process lapis-p2p control server driven by a scenario file.
//!
//! Scenario (`fixtures/p2p/scenarios/*.json`): `{"steps":[...], "pullError"?:{code,message}}`.
//! The script starts when the pull arrives (or, for a resumed transfer, at the first
//! `v1.transfer.list`). Each step runs these keys in this order:
//! - `advance` N (and `by` S, default 1): move the fake clock N seconds in S-second hops,
//!   sleeping a little in real time per hop so the session sees each one;
//! - `listState`: the state `v1.transfer.list` reports from now on;
//! - `deliver` NAME (and `extra`): copy `fixtures/p2p/NAME` into the transfer directory,
//!   plus an empty folder called `extra` inside it;
//! - `event`: `{type, data}` pushed to subscribers (`{id}` and `{peer}` are filled in);
//! - `expectCancel`: block until `v1.transfer.cancel` arrives.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use lapis_p2p::daemon::{Conn, Connector};
use serde_json::{json, Value};

use super::{fixtures, FakeClock};

type Writer = Arc<Mutex<Box<dyn Write + Send>>>;

/// Real time slept per fake hop.
const HOP_SLEEP: Duration = Duration::from_millis(20);
pub const TRANSFER_ID: &str = "tr-1";

#[derive(Default)]
pub struct Shared {
    pub device_id: String,
    pub scenario: Value,
    pub started: bool,
    pub pulled: bool,
    pub list_state: String,
    pub done: i64,
    pub total: i64,
    pub error: String,
    pub peer: String,
    pub share: String,
    pub directory: String,
    pub pulls: Vec<Value>,
    pub cancels: Vec<String>,
    pub subscribers: Vec<Writer>,
    pub seq: u64,
    pub preexisting: bool,
    /// Set once the script has run all its steps.
    pub script_done: bool,
}

pub type State = Arc<Mutex<Shared>>;

pub fn lock(state: &State) -> std::sync::MutexGuard<'_, Shared> {
    state.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn load(name: &str) -> Value {
    let path = fixtures().join("scenarios").join(format!("{name}.json"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn status(s: &Shared) -> Value {
    json!({"id": TRANSFER_ID, "direction": "in", "peer": s.peer, "name": "small-game",
        "state": s.list_state, "files": 3, "bytesTotal": s.total, "bytesDone": s.done,
        "directory": s.directory, "share": s.share, "error": s.error})
}

fn send(writer: &Writer, value: &Value) {
    let mut w = writer.lock().unwrap_or_else(|e| e.into_inner());
    let _ = writeln!(w, "{value}");
    let _ = w.flush();
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

fn begin(state: &State, clock: &Arc<FakeClock>) {
    let mut s = lock(state);
    if s.started {
        return;
    }
    s.started = true;
    drop(s);
    let (state, clock) = (state.clone(), clock.clone());
    thread::spawn(move || script(&state, &clock));
}

fn script(state: &State, clock: &Arc<FakeClock>) {
    let steps = lock(state).scenario["steps"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    for step in steps {
        let hops = step["advance"].as_u64().unwrap_or(0);
        let by = step["by"].as_u64().unwrap_or(1).max(1);
        for _ in 0..hops.div_ceil(by) {
            clock.advance(Duration::from_secs(by));
            thread::sleep(HOP_SLEEP);
        }
        if let Some(list_state) = step["listState"].as_str() {
            lock(state).list_state = list_state.to_owned();
        }
        if let Some(name) = step["deliver"].as_str() {
            let dir = lock(state).directory.clone();
            let target = PathBuf::from(dir).join(name);
            copy_dir(&fixtures().join(name), &target);
            if let Some(extra) = step["extra"].as_str() {
                std::fs::create_dir_all(target.join(extra)).unwrap();
            }
        }
        if let Some(event) = step.get("event") {
            push(state, event);
        }
        if step["expectCancel"].as_bool() == Some(true) {
            for _ in 0..1000 {
                if !lock(state).cancels.is_empty() {
                    break;
                }
                thread::sleep(Duration::from_millis(10));
            }
        }
    }
    lock(state).script_done = true;
}

fn push(state: &State, event: &Value) {
    let mut s = lock(state);
    s.seq += 1;
    let text = event
        .to_string()
        .replace("{id}", TRANSFER_ID)
        .replace("{peer}", &s.peer);
    let event: Value = serde_json::from_str(&text).unwrap();
    if event["type"] == "transfer.progress" || event["type"] == "transfer.accepted" {
        s.done = event["data"]["bytesDone"].as_i64().unwrap_or(0);
        s.total = event["data"]["bytesTotal"].as_i64().unwrap_or(0);
    }
    let message = json!({"jsonrpc":"2.0","method":"v1.event","params":{
        "seq": s.seq, "time": "2026-01-01T00:00:00Z", "type": event["type"], "data": event["data"]}});
    for writer in s.subscribers.clone() {
        send(&writer, &message);
    }
}

fn handle(state: &State, clock: &Arc<FakeClock>, writer: &Writer, request: &Value) {
    let id = request["id"].clone();
    let params = &request["params"];
    let reply = |result: Value| send(writer, &json!({"jsonrpc":"2.0","id":id,"result":result}));
    match request["method"].as_str().unwrap_or_default() {
        "v1.status" => reply(json!({"deviceId": lock(state).device_id})),
        "v1.events.subscribe" => {
            lock(state).subscribers.push(writer.clone());
            reply(json!({"subscribed": true}));
        }
        "v1.transfer.pull" => {
            let mut s = lock(state);
            s.pulls.push(params.clone());
            if let Some(error) = s.scenario.get("pullError") {
                send(writer, &json!({"jsonrpc":"2.0","id":id,"error":error}));
                return;
            }
            s.pulled = true;
            s.list_state = "active".to_owned();
            s.peer = params["peer"].as_str().unwrap_or_default().to_owned();
            s.share = params["share"].as_str().unwrap_or_default().to_owned();
            s.directory = params["directory"].as_str().unwrap_or_default().to_owned();
            let result = status(&s);
            drop(s);
            reply(result);
            begin(state, clock);
        }
        "v1.transfer.list" => {
            let s = lock(state);
            let list = if s.pulled || s.preexisting {
                vec![status(&s)]
            } else {
                vec![]
            };
            let preexisting = s.preexisting;
            drop(s);
            reply(json!(list));
            if preexisting {
                begin(state, clock);
            }
        }
        "v1.transfer.cancel" => {
            let mut s = lock(state);
            s.cancels
                .push(params["id"].as_str().unwrap_or_default().to_owned());
            s.list_state = "cancelled".to_owned();
            drop(s);
            reply(json!({}));
        }
        other => send(
            writer,
            &json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":format!("no {other}")}}),
        ),
    }
}

fn serve_conn(
    state: State,
    clock: Arc<FakeClock>,
    mut reader: Box<dyn BufRead + Send>,
    writer: Writer,
) {
    let mut line = String::new();
    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        if let Ok(request) = serde_json::from_str::<Value>(&line) {
            handle(&state, &clock, &writer, &request);
        }
    }
}

/// Connects to the fake daemon whatever address it is given.
pub struct TestConnector {
    pub port: u16,
}

impl Connector for TestConnector {
    fn connect(&self, _address: &str) -> std::io::Result<Conn> {
        let stream = TcpStream::connect(("127.0.0.1", self.port))?;
        let writer = stream.try_clone()?;
        Ok(Conn {
            reader: Box::new(BufReader::new(stream)),
            writer: Box::new(writer),
        })
    }
}

/// Starts a loopback server; returns its port.
pub fn serve_tcp(state: &State, clock: &Arc<FakeClock>) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (state, clock) = (state.clone(), clock.clone());
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let writer: Writer = Arc::new(Mutex::new(Box::new(stream.try_clone().unwrap())));
            let (state, clock) = (state.clone(), clock.clone());
            thread::spawn(move || {
                serve_conn(state, clock, Box::new(BufReader::new(stream)), writer)
            });
        }
    });
    port
}

/// Starts a Unix-socket server at `path`.
#[cfg(unix)]
pub fn serve_unix(state: &State, clock: &Arc<FakeClock>, path: &Path) {
    let listener = std::os::unix::net::UnixListener::bind(path).unwrap();
    let (state, clock) = (state.clone(), clock.clone());
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let writer: Writer = Arc::new(Mutex::new(Box::new(stream.try_clone().unwrap())));
            let (state, clock) = (state.clone(), clock.clone());
            thread::spawn(move || {
                serve_conn(state, clock, Box::new(BufReader::new(stream)), writer)
            });
        }
    });
}
