//! Loads core's vendored sidecar fixtures (`fixtures/core/sidecar/`) and replays them against
//! the in-process [`Server`] with the matching rules of lapis-remote-store's replay: `jsonrpc`,
//! `id` and `method` exact; errors by `code`, `data.code`, `data.retryable` and `data.paths`
//! (the message is not compared); results and notification params exact; `progress`
//! optional; answers to `$/cancel`-led ids ignored; `expectClosed` = closed and silent.
//! A fixture that does not start with `initialize` gets `initialize/ok`'s exchange first.

use std::collections::HashSet;
use std::path::PathBuf;

use lapis_p2p_sync::Server;
use serde_json::Value;

pub fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/core/sidecar")
}

/// One fixture as JSON.
pub fn load(name: &str) -> Value {
    let path = dir().join(format!("{name}.json"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{name}: {e}"));
    serde_json::from_str(&text).unwrap()
}

/// The steps of a fixture.
pub fn steps(name: &str) -> Vec<Value> {
    load(name)["exchange"].as_array().unwrap().clone()
}

/// The first `send` params of a fixture whose method is `method`.
pub fn sent_params(name: &str, method: &str) -> Value {
    steps(name)
        .iter()
        .find(|s| s["send"]["method"] == method)
        .map(|s| s["send"]["params"].clone())
        .unwrap_or_else(|| panic!("{name}: no {method}"))
}

pub struct Replay {
    steps: Vec<Value>,
    cancelled: HashSet<String>,
    pub buffered: Vec<Value>,
}

impl Replay {
    pub fn new(name: &str) -> Self {
        let mut steps = steps(name);
        if steps[0]["send"]["method"] != "initialize" {
            let mut all = self::steps("initialize/ok");
            all.extend(steps);
            steps = all;
        }
        Self {
            steps,
            cancelled: HashSet::new(),
            buffered: Vec::new(),
        }
    }

    pub fn run(&mut self, server: &mut Server<'_>) {
        for step in self.steps.clone() {
            if let Some(send) = step.get("send") {
                if send["method"] == "$/cancel" {
                    self.cancelled.insert(send["params"]["id"].to_string());
                }
                let lines = server.handle_line(send.to_string().as_bytes());
                self.take(&lines);
            } else if let Some(want) = step.get("expect") {
                self.expect(server, want);
            } else if step.get("expectClosed") == Some(&Value::Bool(true)) {
                assert!(server.closed(), "the server is still open");
                assert!(server.tick().is_empty());
                assert!(server
                    .handle_line(
                        b"{\"jsonrpc\":\"2.0\",\"id\":99,\"method\":\"status\",\"params\":{}}"
                    )
                    .is_empty());
            } else {
                panic!("unknown step {step}");
            }
        }
    }

    fn take(&mut self, lines: &[String]) {
        self.buffered.extend(super::parsed(lines));
        let cancelled = &self.cancelled;
        self.buffered
            .retain(|m| m.get("method").is_some() || !cancelled.contains(&m["id"].to_string()));
    }

    fn find(&mut self, want: &Value) -> Option<Value> {
        let at = self
            .buffered
            .iter()
            .position(|m| match want["method"].as_str() {
                Some(method) => m["method"] == method,
                None => m.get("method").is_none() && m["id"] == want["id"],
            })?;
        Some(self.buffered.remove(at))
    }

    fn expect(&mut self, server: &mut Server<'_>, want: &Value) {
        if want["method"] == "progress" {
            // Optional; any progress sent must name a request.
            for m in self.buffered.iter().filter(|m| m["method"] == "progress") {
                assert!(m["params"]["requestId"].is_u64(), "{m}");
            }
            return;
        }
        let mut got = self.find(want);
        for _ in 0..3 {
            if got.is_some() {
                break;
            }
            let lines = server.tick();
            self.take(&lines);
            got = self.find(want);
        }
        let got = got.unwrap_or_else(|| panic!("nothing matches {want}; have {:?}", self.buffered));
        if want.get("method").is_some() {
            assert_eq!(got["params"], want["params"], "{}", want["method"]);
        } else if let Some(err) = want.get("error") {
            let e = &got["error"];
            assert!(!e.is_null(), "want an error, got {got}");
            assert_eq!(e["code"], err["code"], "{got}");
            for member in ["code", "retryable", "paths"] {
                assert_eq!(
                    e["data"].get(member),
                    err["data"].get(member),
                    "data.{member}: {got}"
                );
            }
        } else {
            assert!(got.get("error").is_none(), "want a result, got {got}");
            assert_eq!(got["result"], want["result"]);
        }
    }
}
