//! Replaying exchange fixtures (`send` = host to sidecar, `expect` = sidecar to host) through
//! the wire against the fake network.
//!
//! What core's friend fixtures need around them is in `setup.rs`, keyed by file name; the
//! replay renames the placeholder ids, overwrites `params.pairing` of a `friend.pairAccept`
//! send with the invite it made (when the setup has one) and skips the `not_compared` fields.
#![allow(dead_code)]

use std::path::{Path, PathBuf};

use lapis_p2p_friends::channel::{AppChannel, Pairing};
use lapis_p2p_friends::contract::wrapper::{encode, from_base64};
use serde_json::{json, Value};

use super::host::HostSim;
use super::setup::{setup_of, Setup};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

/// Core's vendored friend fixtures.
pub fn dir() -> PathBuf {
    core_dir().join("friends")
}

/// Core's vendored sidecar fixtures.
pub fn core_dir() -> PathBuf {
    root().join("core/sidecar")
}

/// The `.json` file names of `folder`, sorted.
pub fn names(folder: &Path) -> Vec<String> {
    let mut found: Vec<String> = std::fs::read_dir(folder)
        .map(|entries| {
            entries
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.ends_with(".json"))
                .collect()
        })
        .unwrap_or_default();
    found.sort();
    found
}

pub fn load(path: &Path) -> Value {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path:?}: {e}"));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{path:?}: {e}"))
}

/// Whether `actual` is `expected`, except at the JSON pointers in `skip`, where only the
/// member's presence counts.
pub fn matches(expected: &Value, actual: &Value, skip: &[&str]) -> bool {
    same(expected, actual, skip, "")
}

fn same(expected: &Value, actual: &Value, skip: &[&str], at: &str) -> bool {
    if skip.contains(&at) {
        return true;
    }
    match (expected, actual) {
        (Value::Object(e), Value::Object(a)) => {
            e.len() == a.len()
                && e.iter().all(|(k, v)| {
                    a.get(k)
                        .is_some_and(|x| same(v, x, skip, &format!("{at}/{k}")))
                })
        }
        (Value::Array(e), Value::Array(a)) => {
            e.len() == a.len()
                && e.iter()
                    .zip(a)
                    .enumerate()
                    .all(|(i, (e, a))| same(e, a, skip, &format!("{at}/{i}")))
        }
        _ => expected == actual,
    }
}

fn node_of(host: &HostSim, id: &str) -> lapis_p2p_friends::fake::FakeNode {
    [&host.me, &host.friend, &host.friend2, &host.own]
        .into_iter()
        .find(|n| n.id().as_str() == id)
        .unwrap_or_else(|| panic!("no node {id} in the world"))
        .clone()
}

/// Plays the friend fixture file `name` against the world its setup describes.
pub async fn replay_friend(name: &str, fixture: &Value) {
    let setup = setup_of(name);
    let mut fixture = fixture.clone();
    rename(&mut fixture, setup.ids);
    if name == "errors.json" {
        // Unrelated situations in one file: only these two arise in the default world.
        let steps = fixture["exchange"].as_array_mut().expect("an exchange");
        steps.retain(|s| {
            let message = s.get("send").or_else(|| s.get("expect")).unwrap();
            message["id"] == 2 || message["id"] == 4
        });
    }
    run(&fixture, &setup, true).await;
}

/// Replaces every string value that is a placeholder id.
fn rename(value: &mut Value, ids: &[(&str, &str)]) {
    match value {
        Value::String(s) => {
            if let Some((_, to)) = ids.iter().find(|(from, _)| from == s) {
                *s = (*to).to_owned();
            }
        }
        Value::Object(map) => map.values_mut().for_each(|v| rename(v, ids)),
        Value::Array(items) => items.iter_mut().for_each(|v| rename(v, ids)),
        _ => {}
    }
}

/// Plays one of core's own fixtures (default world, no start of its own). With `init` false
/// the replay does nothing before the first step.
pub async fn replay(fixture: &Value, init: bool) {
    run(fixture, &Setup::DEFAULT, init).await;
}

async fn run(fixture: &Value, setup: &Setup, init: bool) {
    let mut host = HostSim::new();
    if !setup.app_messages {
        host.net.set_app_messages(&host.me, false);
    }
    for id in setup.offline {
        host.net.set_online(&node_of(&host, id), false);
    }
    if let Some(ms) = setup.last_seen_at_ms {
        *host.spy.last_seen.lock().unwrap() = Some(ms);
    }
    let _inbox = host.listen(&host.friend).await;
    let steps = fixture["exchange"].as_array().expect("an exchange");
    let mut used: Vec<usize> = Vec::new();
    if init {
        host.init().await;
        host.wait_until(|m| {
            m.iter()
                .any(|v| v["method"] == "statusChanged" && v["params"]["daemon"] == "connected")
        })
        .await;
        host.settle().await;
        // The start's own answers share ids with the fixture's requests.
        let messages = host.messages();
        used.extend((0..messages.len()).filter(|&i| messages[i].get("id").is_some()));
    }
    let mut invite = String::new();
    if let Some(from) = setup.invite_from {
        let node = host.net.add_node(from);
        invite = node.pair_start(600).await.unwrap();
    }
    for incoming in setup.incoming {
        let from = node_of(&host, incoming.from);
        let bytes = from_base64(incoming.message).unwrap();
        let mode = lapis_p2p_friends::channel::SendMode::direct();
        from.send(host.me.id(), incoming.topic, encode(&bytes), mode)
            .await
            .unwrap();
    }
    play(&mut host, steps, &mut used, setup, &invite).await;
}

async fn play(
    host: &mut HostSim,
    steps: &[Value],
    used: &mut Vec<usize>,
    setup: &Setup,
    invite: &str,
) {
    for step in steps {
        if let Some(send) = step.get("send") {
            let mut send = send.clone();
            if !invite.is_empty() && send["method"] == "friend.pairAccept" {
                send["params"]["pairing"] = json!(invite);
            }
            host.raw(&send.to_string()).await;
        } else if let Some(expect) = step.get("expect") {
            expect_message(host, expect, used, setup).await;
        } else if step.get("expectClosed") == Some(&json!(true)) {
            host.closed().await;
        } else {
            panic!("unknown step {step}");
        }
    }
}
async fn expect_message(host: &HostSim, expect: &Value, used: &mut Vec<usize>, setup: &Setup) {
    let is_answer = expect.get("id").is_some();
    let found = |messages: &[Value], used: &[usize]| {
        messages.iter().position(|m| {
            let index = messages.iter().position(|x| std::ptr::eq(x, m)).unwrap();
            let same_kind = if is_answer {
                m["id"] == expect["id"]
            } else {
                m.get("id").is_none() && m["method"] == expect["method"]
            };
            same_kind && !used.contains(&index)
        })
    };
    let snapshot = used.clone();
    host.wait_until(|m| found(m, &snapshot).is_some()).await;
    let messages = host.messages();
    let at = found(&messages, used).unwrap();
    assert!(
        matches(expect, &messages[at], setup.not_compared),
        "expected {expect}\n     got {}",
        messages[at]
    );
    used.push(at);
}
