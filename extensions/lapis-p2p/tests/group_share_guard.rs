//! The `lapis-sync` share is never served to a peer that is not `full` or `admin`: an entry
//! opened through `allow` or `allowAllTrusted` is closed at open and before every pass, and
//! a share that cannot be closed is `group.config`. So is an open share of another name over
//! the sync folder (`overlap`). A opens the store, B is `full`, C is `restricted`.

mod support;

#[path = "group_share_guard/overlap.rs"]
mod overlap;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use lapis_p2p::daemon::{Daemon, RpcError};
use lapis_p2p::group::{GroupErrorCode, GroupStore};
use serde_json::{json, Value};
use support::fake_mesh::FakeNode;
use support::group_world::{blake3_hex, test_limits, World, IDS};
use tempfile::TempDir;

const A: &str = IDS[0];
const B: &str = IDS[1];
const C: &str = IDS[2];

/// The batch `b1` of A.
const OP: &str = "ops/00000000000000000001-b1.json";

/// A's daemon with switches: drop writes to existing shares, or remove the first share
/// just before the next such write (a concurrent writer shifting the indexes).
#[derive(Clone)]
struct Tamper {
    node: FakeNode,
    ignore_writes: Arc<AtomicBool>,
    shift_once: Arc<AtomicBool>,
}

impl Daemon for Tamper {
    fn call(&self, method: &str, params: Value) -> Result<Value, RpcError> {
        let repair = method == "v1.config.set"
            && params["path"]
                .as_str()
                .is_some_and(|p| p.starts_with("shares.") && p != "shares.-");
        if repair && self.ignore_writes.load(Ordering::SeqCst) {
            return Ok(json!({"ok": true}));
        }
        if repair && self.shift_once.swap(false, Ordering::SeqCst) {
            let mut config = self.node.mesh.config(&self.node.id);
            config["shares"].as_array_mut().unwrap().remove(0);
            self.node.mesh.set_config(&self.node.id, config);
        }
        self.node.call(method, params)
    }
}

/// A, B (`full` for A) and C (`restricted` for A), both linked to A; A holds batch `b1`.
fn world() -> World {
    let mut w = World::bare(3, test_limits());
    w.mesh.trust(A, B, "full");
    w.mesh.trust(B, A, "full");
    w.mesh.trust(A, C, "restricted");
    w.mesh.trust(C, A, "full");
    w.mesh.link(A, B, true);
    w.mesh.link(A, C, true);
    w.store(0).push_ops("b1", b"op").unwrap();
    w
}

fn root(w: &World) -> PathBuf {
    w.data(0).join("group").join("share")
}

fn shares(w: &World) -> Vec<Value> {
    w.mesh.config(A)["shares"].as_array().unwrap().clone()
}

fn set_shares(w: &World, shares: Value) {
    let mut config = w.mesh.config(A);
    config["shares"] = shares;
    w.mesh.set_config(A, config);
}

/// Replaces A's shares with `lapis-sync` at our path, with these access fields.
fn open_share(w: &World, allow: &[&str], all_trusted: bool) {
    set_shares(
        w,
        json!([{"name": "lapis-sync", "path": root(w).to_str().unwrap(),
            "allow": allow, "allowAllTrusted": all_trusted}]),
    );
}

/// Device `i` pulls `file` of A's share; whether it arrived.
fn pulls(w: &World, i: usize, file: &str) -> bool {
    let dir = TempDir::new().unwrap();
    let params = json!({"peer": A, "share": format!("lapis-sync/{file}"),
        "directory": dir.path().to_str().unwrap()});
    w.devs[i].node.call("v1.transfer.pull", params).unwrap();
    dir.path().join(file.rsplit('/').next().unwrap()).is_file()
}

/// Opens A's store again on a tampering daemon.
fn open_tampered(w: &mut World, t: &Tamper) -> lapis_p2p::group::Result<GroupStore> {
    w.devs[0].store = None;
    let events = t.node.events();
    GroupStore::open(w.config(0), Box::new(t.clone()), events, w.clock.clone())
}

fn tamper(w: &World) -> Tamper {
    Tamper {
        node: w.devs[0].node.clone(),
        ignore_writes: Arc::default(),
        shift_once: Arc::default(),
    }
}

#[test]
fn a_restricted_peer_in_allow_cannot_pull_after_open() {
    let mut w = world();
    open_share(&w, &[C], false);
    assert!(pulls(&w, 2, OP), "the open share is served to C");
    w.reopen(0);
    assert!(!pulls(&w, 2, OP), "a restricted peer pulled the sync data");
}

#[test]
fn an_allow_all_trusted_share_is_closed_at_open() {
    let mut w = world();
    open_share(&w, &[], true);
    assert!(pulls(&w, 2, OP), "the open share is served to C");
    w.reopen(0);
    assert!(!pulls(&w, 2, OP), "a restricted peer pulled the sync data");
}

#[test]
fn a_share_opened_while_running_is_closed_by_the_next_pass() {
    let mut w = world();
    assert!(!pulls(&w, 2, OP));
    open_share(&w, &[C], true);
    w.store(0).pass().unwrap();
    assert!(!pulls(&w, 2, OP), "a restricted peer pulled the sync data");
    let notes = w.store(0).status().notes;
    assert!(
        notes.iter().any(|n| n.contains("lapis-sync")),
        "no repair note: {notes:?}"
    );
}

#[test]
fn a_repair_that_does_not_stick_is_group_config() {
    let mut w = world();
    let t = tamper(&w);
    t.ignore_writes.store(true, Ordering::SeqCst);
    open_share(&w, &[C], false);
    let opened = open_tampered(&mut w, &t);
    assert_eq!(opened.err().unwrap().code, GroupErrorCode::Config);

    // While running: the pass fails and nothing is sent or pulled.
    set_shares(&w, json!([]));
    let mut store = open_tampered(&mut w, &t).unwrap();
    open_share(&w, &[], true);
    let before = w.mesh.calls(A).len();
    let error = store.pass().unwrap_err();
    assert_eq!(error.code, GroupErrorCode::Config);
    assert!(error.message.contains("lapis-sync"), "{}", error.message);
    assert_eq!(store.status().code.as_deref(), Some("group.config"));
    let transfers: Vec<String> = w.mesh.calls(A)[before..]
        .iter()
        .filter(|(m, _)| m.starts_with("v1.transfer."))
        .map(|(m, _)| m.clone())
        .collect();
    assert!(transfers.is_empty(), "{transfers:?}");
}

#[test]
fn an_open_share_that_cannot_be_closed_takes_no_new_data() {
    let mut w = world();
    let t = tamper(&w);
    let mut store = open_tampered(&mut w, &t).unwrap();
    t.ignore_writes.store(true, Ordering::SeqCst);
    open_share(&w, &[C], false);
    let files = w.share_snapshot(0);
    let sends = w.mesh.calls_of(A, "v1.transfer.send").len();
    let error = store.push_ops("b2", b"new").unwrap_err();
    assert_eq!(error.code, GroupErrorCode::Config);
    let blob = w.data(0).join("blob.bin");
    std::fs::write(&blob, b"blob").unwrap();
    let error = store.put_blob(&blake3_hex(b"blob"), &blob).unwrap_err();
    assert_eq!(error.code, GroupErrorCode::Config);
    assert_eq!(w.share_snapshot(0), files, "the open share took new files");
    assert_eq!(w.mesh.calls_of(A, "v1.transfer.send").len(), sends);
}

#[test]
fn a_repair_keeps_the_other_members_and_shares() {
    let mut w = world();
    // Open, but elsewhere: a share over the sync folder is refused (see `overlap`).
    let games = json!({"name": "games", "path": w.data(1).to_str().unwrap(),
        "allow": [C], "allowAllTrusted": true});
    let ours = json!({"name": "lapis-sync", "path": root(&w).to_str().unwrap(),
        "allow": [C], "allowAllTrusted": true, "comment": "kept"});
    set_shares(&w, json!([games, ours]));
    let before = w.mesh.calls_of(A, "v1.config.set").len();
    w.reopen(0);

    let now = shares(&w);
    assert_eq!(now.len(), 2);
    assert_eq!(now[0], games, "another share changed");
    assert_eq!(now[1]["name"], "lapis-sync");
    assert_eq!(now[1]["path"], root(&w).to_str().unwrap());
    assert_eq!(now[1]["comment"], "kept");
    assert_eq!(now[1]["allow"], json!([]));
    assert_eq!(now[1]["allowAllTrusted"], false);
    let writes = w.mesh.calls_of(A, "v1.config.set")[before..].to_vec();
    assert_eq!(
        writes,
        [
            json!({"path": "shares.1.allowAllTrusted", "value": false}),
            json!({"path": "shares.1.allow", "value": []}),
        ]
    );
    assert!(w.mesh.calls_of(A, "v1.config.replace").is_empty());
}

#[test]
fn a_shifted_index_during_a_repair_only_narrows_access() {
    let mut w = world();
    let path = root(&w).to_str().unwrap().to_owned();
    let share = |name: &str, allow: Value| json!({"name": name, "path": path, "allow": allow});
    set_shares(
        &w,
        json!([
            share("first", json!([])),
            share("lapis-sync", json!([C])),
            share("next", json!([B, C]))
        ]),
    );
    let t = tamper(&w);
    t.shift_once.store(true, Ordering::SeqCst);
    let opened = open_tampered(&mut w, &t);

    // Every write after the shift went to `next` or to us: names and paths are untouched
    // and no access list grew.
    let now = shares(&w);
    let names: Vec<&str> = now.iter().filter_map(|s| s["name"].as_str()).collect();
    assert_eq!(names, ["lapis-sync", "next"]);
    assert!(now.iter().all(|s| s["path"] == path.as_str()));
    assert!(now.iter().all(|s| s["allowAllTrusted"] != true));
    assert!(now[1]["allow"] == json!([]) || now[1]["allow"] == json!([B, C]));
    // Either we are closed now, or nothing is shared and the open failed.
    match opened {
        Ok(_) => assert_eq!(now[0]["allow"], json!([])),
        Err(e) => assert_eq!(e.code, GroupErrorCode::Config),
    }
}

#[test]
fn a_full_member_still_pulls_after_a_repair() {
    let mut w = world();
    open_share(&w, &[C], true);
    w.reopen(0);
    assert!(pulls(&w, 1, OP), "B is full and pulls every share");
}
