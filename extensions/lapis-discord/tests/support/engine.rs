//! A fake engine: drives `serve()` over two in-memory pipes with the fake Discord, a fake
//! focus probe and a tokio clock, answers `getGame`/`getPresenceText` from tables, and
//! records everything the sidecar sends.

use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use lapis_discord::{serve, Clock, Deps, TokioClock};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::Instant;

use super::events::game_json;
use super::{until, Fake, FakeProbe, NOW};

/// How the fake engine answers a request.
#[derive(Debug, Clone)]
pub enum Reply {
    Result(Value),
    /// `(code, data.code)`.
    Error(i64, Option<&'static str>),
    /// Never answered.
    Silent,
}

/// A request the sidecar sent.
#[derive(Debug, Clone)]
pub struct Req {
    pub id: Value,
    pub method: String,
    pub params: Value,
    pub at: Instant,
}

#[derive(Debug, Default)]
pub struct Seen {
    pub responses: HashMap<i64, Value>,
    pub notifications: Vec<(String, Value)>,
    pub requests: Vec<Req>,
}

#[derive(Debug, Default)]
pub struct Tables {
    pub games: HashMap<String, Reply>,
    pub texts: HashMap<(String, String), Reply>,
}

pub struct Harness {
    pub fake: Fake,
    pub probe: FakeProbe,
    pub clock: TokioClock,
    pub logs: Arc<Mutex<Vec<String>>>,
    pub seen: Arc<Mutex<Seen>>,
    pub tables: Arc<Mutex<Tables>>,
    to_sidecar: Option<mpsc::UnboundedSender<String>>,
    task: Option<JoinHandle<std::io::Result<()>>>,
    next_id: i64,
}

fn answer_line(id: &Value, reply: &Reply) -> Option<String> {
    let msg = match reply {
        Reply::Result(v) => json!({"jsonrpc": "2.0", "id": id, "result": v}),
        Reply::Error(code, data) => {
            let mut error = json!({"code": code, "message": "fake"});
            if let Some(data) = data {
                error["data"] = json!({"code": data, "retryable": false});
            }
            json!({"jsonrpc": "2.0", "id": id, "error": error})
        }
        Reply::Silent => return None,
    };
    Some(msg.to_string())
}

impl Harness {
    /// Starts `serve()` with `config` as the config file; the fake Discord is up.
    pub fn start(config: Value) -> Harness {
        Harness::start_at(config, NOW)
    }

    /// [`Harness::start`] with the clock at `now_ms` (Unix milliseconds).
    pub fn start_at(config: Value, now_ms: u64) -> Harness {
        let fake = Fake::default();
        fake.set_up(true);
        let probe = FakeProbe::default();
        let clock = TokioClock::new(now_ms);
        let logs: Arc<Mutex<Vec<String>>> = Arc::default();
        let seen: Arc<Mutex<Seen>> = Arc::default();
        let tables: Arc<Mutex<Tables>> = Arc::default();
        let (mut host_in, sidecar_in) = tokio::io::duplex(1 << 20);
        let (sidecar_out, host_out) = tokio::io::duplex(1 << 20);
        let log_sink = logs.clone();
        let detected_flag = fake.detected.clone();
        let deps = Deps {
            connector: fake.clone(),
            probe: Arc::new(probe.clone()),
            clock: Arc::new(clock),
            log: Arc::new(move |line: &str| log_sink.lock().unwrap().push(line.to_owned())),
            detect_discord: Arc::new(move || detected_flag.load(Ordering::SeqCst)),
            config: config.as_object().cloned().unwrap_or_default(),
            pid: 4242,
        };
        let task = tokio::spawn(serve(sidecar_in, sidecar_out, deps));
        let (tx, mut rx) = mpsc::unbounded_channel::<String>();
        tokio::spawn(async move {
            while let Some(mut line) = rx.recv().await {
                line.push('\n');
                if host_in.write_all(line.as_bytes()).await.is_err() {
                    return;
                }
            }
        });
        // Weak, so closing the harness's sender ends the sidecar's stdin.
        let (seen2, tables2, answers) = (seen.clone(), tables.clone(), tx.downgrade());
        tokio::spawn(async move {
            let mut lines = BufReader::new(host_out).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let msg: Value = serde_json::from_str(&line).unwrap();
                let method = msg["method"].as_str().map(str::to_owned);
                match (msg.get("id"), method) {
                    (Some(id), Some(method)) => {
                        let params = msg["params"].clone();
                        let reply = {
                            let t = tables2.lock().unwrap();
                            let game = params["gameId"].as_str().unwrap_or("").to_owned();
                            let lang = params["language"].as_str().unwrap_or("").to_owned();
                            match method.as_str() {
                                "getGame" => t.games.get(&game).cloned(),
                                "getPresenceText" => t.texts.get(&(game, lang)).cloned(),
                                _ => None,
                            }
                        };
                        let req = Req {
                            id: id.clone(),
                            method,
                            params,
                            at: Instant::now(),
                        };
                        seen2.lock().unwrap().requests.push(req);
                        let line = reply.and_then(|r| answer_line(id, &r));
                        if let (Some(line), Some(tx)) = (line, answers.upgrade()) {
                            let _ = tx.send(line);
                        }
                    }
                    (None, Some(method)) => {
                        let params = msg["params"].clone();
                        seen2.lock().unwrap().notifications.push((method, params));
                    }
                    (Some(id), None) => {
                        let id = id.as_i64().unwrap();
                        seen2.lock().unwrap().responses.insert(id, msg);
                    }
                    (None, None) => panic!("bad line {line}"),
                }
            }
        });
        Harness {
            fake,
            probe,
            clock,
            logs,
            seen,
            tables,
            to_sidecar: Some(tx),
            task: Some(task),
            next_id: 0,
        }
    }

    pub fn now_ms(&self) -> u64 {
        self.clock.now_unix_ms()
    }

    pub fn send_raw(&self, line: &str) {
        if let Some(tx) = &self.to_sidecar {
            let _ = tx.send(line.to_owned());
        }
    }

    pub fn send(&self, msg: Value) {
        self.send_raw(&msg.to_string());
    }

    pub fn notify(&self, method: &str, params: Value) {
        self.send(json!({"jsonrpc": "2.0", "method": method, "params": params}));
    }

    pub fn event(&self, params: Value) {
        self.notify("event", params);
    }

    /// Sends a request and waits for its response (the whole message).
    pub async fn request(&mut self, method: &str, params: Value) -> Value {
        self.next_id += 1;
        let id = self.next_id;
        self.send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        let seen = self.seen.clone();
        until(|| seen.lock().unwrap().responses.contains_key(&id)).await;
        let response = seen.lock().unwrap().responses[&id].clone();
        response
    }

    /// `initialize` with these host params; returns the response.
    pub async fn initialize(&mut self, host_params: Value) -> Value {
        let params = json!({
            "protocolVersion": 1,
            "kind": "Service",
            "deviceId": "9e2a0000-0000-4000-8000-000000000001",
            "engineVersion": "0.1.0-beta.11",
            "hostParams": host_params,
        });
        self.request("initialize", params).await
    }

    pub fn game(&self, game_id: &str, reply: Reply) {
        let mut t = self.tables.lock().unwrap();
        t.games.insert(game_id.to_owned(), reply);
    }

    pub fn text(&self, game_id: &str, language: &str, reply: Reply) {
        let mut t = self.tables.lock().unwrap();
        t.texts
            .insert((game_id.to_owned(), language.to_owned()), reply);
    }

    pub fn requests(&self, method: &str) -> Vec<Req> {
        let seen = self.seen.lock().unwrap();
        seen.requests
            .iter()
            .filter(|r| r.method == method)
            .cloned()
            .collect()
    }

    pub fn answer(&self, id: &Value, reply: Reply) {
        if let Some(line) = answer_line(id, &reply) {
            self.send_raw(&line);
        }
    }

    pub fn statuses(&self) -> Vec<Value> {
        let seen = self.seen.lock().unwrap();
        seen.notifications
            .iter()
            .filter(|(m, _)| m == "statusChanged")
            .map(|(_, p)| p.clone())
            .collect()
    }

    pub fn logs(&self) -> Vec<String> {
        self.logs.lock().unwrap().clone()
    }

    /// Every activity Discord got (`null` for a clear).
    pub fn activities(&self) -> Vec<Value> {
        self.fake.activities().into_iter().map(|(_, a)| a).collect()
    }

    pub fn last_activity(&self) -> Option<Value> {
        self.activities().pop()
    }

    /// Waits until the last activity satisfies `cond`.
    pub async fn wait_activity(&self, mut cond: impl FnMut(&Value) -> bool) {
        until(|| self.last_activity().is_some_and(|a| cond(&a))).await;
    }

    /// Waits until the last activity's `name` is `title`.
    pub async fn wait_shown(&self, title: &str) {
        self.wait_activity(|a| a["name"] == title).await;
    }

    /// Waits until the activity was cleared.
    pub async fn wait_cleared(&self) {
        self.wait_activity(Value::is_null).await;
    }

    /// Closes the sidecar's stdin.
    pub fn close_input(&mut self) {
        self.to_sidecar = None;
    }

    /// Waits for `serve()` to return.
    pub async fn finished(&mut self) -> std::io::Result<()> {
        self.task.take().unwrap().await.unwrap()
    }

    /// Sends `shutdown` and waits for `serve()` to return.
    pub async fn shutdown(&mut self) -> std::io::Result<()> {
        self.notify("shutdown", json!({}));
        self.finished().await
    }

    pub fn serving(&self) -> bool {
        self.task.as_ref().is_some_and(|t| !t.is_finished())
    }
}

/// A started harness, initialized with `host_params`, with `game_id` answering `title`.
pub async fn ready(config: Value, host_params: Value, game_id: &str, title: &str) -> Harness {
    let mut h = Harness::start(config);
    h.game(game_id, Reply::Result(game_json(game_id, title)));
    h.initialize(host_params).await;
    h
}
