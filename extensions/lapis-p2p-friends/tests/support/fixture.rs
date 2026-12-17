//! Replaying exchange fixtures (`send` = host to sidecar, `expect` = sidecar to host) through
//! the wire against the fake network.
//!
//! Our provisional fixtures add two things core's files lack, so the replay of core's own
//! files at beta.11 needs neither: a top-level `world` (how the fake network looks) and the
//! placeholders `"<any>"` (matches any value) and `"<invite>"` (a pairing text made by the
//! world's `pairInviteFrom`). Everything else is core's format.
#![allow(dead_code)]

use std::path::{Path, PathBuf};

use lapis_p2p_friends::channel::{AppChannel, Pairing};
use lapis_p2p_friends::contract::wrapper::{encode, from_base64};
use serde_json::{json, Value};

use super::host::HostSim;

pub const PROVISIONAL: &str = "replace with lapis-core fixtures at v0.1.0-beta.11";

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

/// Our provisional folder.
pub fn dir() -> PathBuf {
    root().join("p2p-friends/contract")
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

/// Whether `actual` is `expected`, where the string `<any>` matches any value.
pub fn matches(expected: &Value, actual: &Value) -> bool {
    match (expected, actual) {
        (Value::String(s), _) if s == "<any>" => true,
        (Value::Object(e), Value::Object(a)) => {
            e.len() == a.len()
                && e.iter()
                    .all(|(k, v)| a.get(k).is_some_and(|x| matches(v, x)))
        }
        (Value::Array(e), Value::Array(a)) => {
            e.len() == a.len() && e.iter().zip(a).all(|(e, a)| matches(e, a))
        }
        _ => expected == actual,
    }
}

fn replace_invite(value: &mut Value, invite: &str) {
    match value {
        Value::String(s) if s == "<invite>" => *s = invite.to_owned(),
        Value::Array(items) => items.iter_mut().for_each(|v| replace_invite(v, invite)),
        Value::Object(map) => map.values_mut().for_each(|v| replace_invite(v, invite)),
        _ => {}
    }
}

fn node_of(host: &HostSim, id: &str) -> lapis_p2p_friends::fake::FakeNode {
    [&host.me, &host.friend, &host.friend2, &host.own]
        .into_iter()
        .find(|n| n.id().as_str() == id)
        .unwrap_or_else(|| panic!("no node {id} in the world"))
        .clone()
}

/// Plays `fixture`. With `init` the replay first does what a host does at start (initialize,
/// then waits for the session); core's initialize fixtures are replayed with `init` false.
pub async fn replay(fixture: &Value, init: bool) {
    let world = fixture.get("world").cloned().unwrap_or_else(|| json!({}));
    let mut host = HostSim::new();
    if world["appMessages"] == false {
        host.net.set_app_messages(&host.me, false);
    }
    for id in world["offline"].as_array().into_iter().flatten() {
        host.net
            .set_online(&node_of(&host, id.as_str().unwrap()), false);
    }
    if let Some(ms) = world["lastSeenAtMs"].as_u64() {
        *host.spy.last_seen.lock().unwrap() = Some(ms);
    }
    let _inbox = host.listen(&host.friend).await;
    if init {
        host.init().await;
        host.wait_until(|m| {
            m.iter()
                .any(|v| v["method"] == "statusChanged" && v["params"]["daemon"] == "connected")
        })
        .await;
        host.settle().await;
    }
    let mut invite = String::new();
    if let Some(from) = world["pairInviteFrom"].as_str() {
        let node = host.net.add_node(from);
        invite = node.pair_start(600).await.unwrap();
    }
    for incoming in world["incoming"].as_array().into_iter().flatten() {
        let from = node_of(&host, incoming["from"].as_str().unwrap());
        let bytes = from_base64(incoming["message"].as_str().unwrap()).unwrap();
        let topic = incoming["topic"].as_str().unwrap();
        from.send(
            host.me.id(),
            topic,
            encode(&bytes),
            lapis_p2p_friends::channel::SendMode::direct(),
        )
        .await
        .unwrap();
    }
    play(&mut host, fixture, &invite).await;
}

async fn play(host: &mut HostSim, fixture: &Value, invite: &str) {
    let mut used: Vec<usize> = Vec::new();
    for step in fixture["exchange"].as_array().expect("an exchange") {
        if let Some(send) = step.get("send") {
            let mut send = send.clone();
            replace_invite(&mut send, invite);
            host.raw(&send.to_string()).await;
        } else if let Some(expect) = step.get("expect") {
            expect_message(host, expect, &mut used).await;
        } else if step.get("expectClosed") == Some(&json!(true)) {
            host.closed().await;
        } else {
            panic!("unknown step {step}");
        }
    }
}

async fn expect_message(host: &HostSim, expect: &Value, used: &mut Vec<usize>) {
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
        matches(expect, &messages[at]),
        "expected {expect}\n     got {}",
        messages[at]
    );
    used.push(at);
}
