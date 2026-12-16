//! Loads core's vendored sidecar fixtures (`fixtures/core/sidecar/`) and replays them against
//! the in-process wire. Adaptations are explicit per test: a working `config` for every
//! `configure`, string replacements (real hashes, temp paths), lenient result members
//! (any value of the same JSON type, or absent when also optional), optional `progress`, and
//! values the store returned (cursors, `authUrl`) substituted into later sends.

use std::collections::HashSet;
use std::path::PathBuf;

use serde_json::Value;

use super::wire::{is_response_to, Wire};

/// One fixture as JSON.
pub fn load(name: &str) -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/core/sidecar")
        .join(format!("{name}.json"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{name}: {e}"));
    serde_json::from_str(&text).unwrap()
}

/// The steps of a fixture.
pub fn steps(fixture: &Value) -> Vec<Value> {
    fixture["exchange"].as_array().unwrap().clone()
}

/// Replaces strings everywhere in `v`: an exact match first, else every occurrence.
pub fn replace_strings(v: &mut Value, from: &str, to: &str) {
    match v {
        Value::String(s) if s == from => *s = to.to_owned(),
        Value::String(s) => *s = s.replace(from, to),
        Value::Array(a) => a.iter_mut().for_each(|x| replace_strings(x, from, to)),
        Value::Object(o) => o.values_mut().for_each(|x| replace_strings(x, from, to)),
        _ => {}
    }
}

#[derive(Default)]
pub struct Adapt {
    /// Replaces `params.config` of every `configure` sent.
    pub config: Option<Value>,
    /// Applied to the whole fixture (sends and expectations), in order.
    pub replace: Vec<(String, String)>,
    /// Pointers into a result or notification params whose value is free (same JSON type);
    /// a string value the store returned replaces the fixture's in later sends.
    pub lenient: Vec<&'static str>,
    /// Lenient pointers that may also be absent.
    pub optional: Vec<&'static str>,
}

pub struct Replay {
    steps: Vec<Value>,
    pos: usize,
    adapt: Adapt,
    cancelled: HashSet<String>,
    /// The last message matched by an `expect`.
    pub last: Value,
}

impl Replay {
    pub fn new(name: &str, adapt: Adapt) -> Self {
        let mut fixture = load(name);
        for (from, to) in &adapt.replace {
            replace_strings(&mut fixture, from, to);
        }
        Self {
            steps: steps(&fixture),
            pos: 0,
            adapt,
            cancelled: HashSet::new(),
            last: Value::Null,
        }
    }

    pub fn len(&self) -> usize {
        self.steps.len()
    }

    /// Runs every remaining step.
    pub async fn run(&mut self, wire: &mut Wire) {
        let end = self.steps.len();
        self.run_to(wire, end).await;
    }

    /// Runs steps up to (not including) `end`.
    pub async fn run_to(&mut self, wire: &mut Wire, end: usize) {
        while self.pos < end {
            let step = self.steps[self.pos].clone();
            self.pos += 1;
            if let Some(send) = step.get("send") {
                self.send(wire, send.clone()).await;
            } else if let Some(expect) = step.get("expect") {
                self.expect(wire, expect).await;
            } else if step.get("expectClosed") == Some(&Value::Bool(true)) {
                wire.expect_closed().await;
            } else {
                panic!("unknown step {step}");
            }
        }
    }

    async fn send(&mut self, wire: &mut Wire, mut msg: Value) {
        if msg["method"] == "configure" {
            if let Some(config) = &self.adapt.config {
                msg["params"]["config"] = config.clone();
            }
        }
        if msg["method"] == "$/cancel" {
            self.cancelled.insert(msg["params"]["id"].to_string());
        }
        wire.send(&msg).await;
    }

    async fn expect(&mut self, wire: &mut Wire, want: &Value) {
        if want["method"] == "progress" {
            // Optional: the sidecar may send fewer or other progress values.
            return;
        }
        let got = if let Some(method) = want["method"].as_str() {
            let got = wire.notification(method).await;
            self.compare(&want["params"], &got["params"], method);
            got
        } else {
            let id = want["id"].clone();
            let got = wire.response(&id).await;
            assert_eq!(got["jsonrpc"], "2.0");
            if let Some(err) = want.get("error") {
                let e = &got["error"];
                assert!(!e.is_null(), "want an error, got {got}");
                assert_eq!(e["code"], err["code"], "{got}");
                for member in ["code", "retryable", "paths"] {
                    if let Some(w) = err["data"].get(member) {
                        assert_eq!(&e["data"][member], w, "data.{member}: {got}");
                    }
                }
            } else {
                assert!(got.get("error").is_none(), "want a result, got {got}");
                self.compare(&want["result"], &got["result"], "result");
            }
            got
        };
        for msg in &wire.buffered {
            if msg["method"] == "progress" {
                assert!(msg["params"]["requestId"].is_u64(), "{msg}");
            }
        }
        // Answers to cancelled requests may come at any time; they are not checked.
        let cancelled = &self.cancelled;
        wire.buffered.retain(|m| {
            !cancelled
                .iter()
                .any(|id| is_response_to(m, &serde_json::from_str(id).unwrap()))
        });
        self.last = got;
    }

    fn compare(&mut self, want: &Value, got: &Value, what: &str) {
        let mut want = want.clone();
        let mut got = got.clone();
        for pointer in &self.adapt.lenient {
            let w = want.pointer(pointer).cloned();
            let g = got.pointer(pointer).cloned();
            match (&w, &g) {
                (Some(w), Some(g)) => {
                    assert_eq!(kind(w), kind(g), "{what}{pointer}: {g}");
                    if let (Value::String(from), Value::String(to)) = (w, g) {
                        if from != to {
                            for step in &mut self.steps[self.pos..] {
                                if let Some(send) = step.get_mut("send") {
                                    replace_strings(send, from, to);
                                }
                            }
                        }
                    }
                }
                (Some(_), None) => assert!(
                    self.adapt.optional.contains(pointer),
                    "{what}{pointer} is missing"
                ),
                (None, Some(_)) => panic!("{what}{pointer} is unexpected"),
                (None, None) => {}
            }
            remove(&mut want, pointer);
            remove(&mut got, pointer);
        }
        assert_eq!(got, want, "{what}");
    }
}

fn kind(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "bool",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

fn remove(v: &mut Value, pointer: &str) {
    let (parent, key) = pointer.rsplit_once('/').unwrap();
    if let Some(Value::Object(o)) = v.pointer_mut(parent) {
        o.remove(key);
    }
}
