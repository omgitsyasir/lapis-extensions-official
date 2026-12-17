//! Whatever drops a `friend.forgetPeer` after its line was read (`$/cancel`, `shutdown`, the
//! queue, a wait), the record is on disk and the removal is made, also by a restarted sidecar,
//! without core asking again.

mod support;

use std::path::Path;

use lapis_p2p_friends::channel::{AppChannel, Role};
use lapis_p2p_friends::contract::forget::Cause;
use lapis_p2p_friends::fake::FakeNode;
use lapis_p2p_friends::service::forget_store;
use lapis_p2p_friends::wire::{MAX_IN_FLIGHT, MAX_WAITING};
use serde_json::{json, Value};
use support::host::{send_params, HostSim};
use support::*;
use tempfile::TempDir;

/// The id of the forget request under test.
const ID: i64 = 900;

async fn started() -> (HostSim, TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let mut host = HostSim::with_state_dir(dir.path());
    host.started().await;
    (host, dir)
}

fn forget_line(id: i64, peer: &str, cause: &str) -> String {
    let params = json!({ "transport": { "kind": "p2p", "id": peer }, "cause": cause });
    json!({"jsonrpc": "2.0", "id": id, "method": "friend.forgetPeer", "params": params}).to_string()
}

fn cancel_line(id: i64) -> String {
    json!({"jsonrpc": "2.0", "method": "$/cancel", "params": {"id": id}}).to_string()
}

fn stored(dir: &Path) -> Vec<(String, Cause)> {
    let found = forget_store::load(dir, &|line| panic!("{line}"));
    found
        .into_iter()
        .map(|(peer, record)| (peer.to_string(), record.cause))
        .collect()
}

fn friend_is_recorded(dir: &TempDir) {
    let found = stored(dir.path());
    let friend = ("FRIEND-0002".to_owned(), Cause::Block);
    assert!(found.contains(&friend), "{found:?}");
}

async fn role_of(host: &HostSim, node: &FakeNode) -> Option<Role> {
    let peers = host.me.peers().await.unwrap();
    let found = peers.into_iter().find(|p| &p.device_id == node.id());
    found.map(|p| p.role)
}

fn answer(host: &HostSim, id: i64) -> Option<Value> {
    host.messages().into_iter().find(|m| m["id"] == id)
}

/// The sidecar stops (if it still runs) and starts again; the friend is then removed.
async fn removed_after_a_restart(mut host: HostSim, dir: &TempDir, running: bool) {
    if running {
        host.shutdown().await.unwrap();
    }
    host.settle().await;
    assert_eq!(role_of(&host, &host.friend).await, Some(Role::restricted()));
    friend_is_recorded(dir);
    host.restart();
    host.started().await;
    assert_eq!(role_of(&host, &host.friend).await, None);
    assert!(stored(dir.path()).is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_forget_cancelled_before_it_first_runs_is_made_after_a_restart() {
    let (mut host, dir) = started().await;
    let lines = [forget_line(ID, "FRIEND-0002", "block"), cancel_line(ID)];
    host.raw(&lines.join("\n")).await;
    host.settle().await;
    assert!(answer(&host, ID).is_none());
    assert_eq!(host.spy.removal_calls(), (0, 0), "it must not have run");
    removed_after_a_restart(host, &dir, true).await;
}

#[tokio::test(start_paused = true)]
async fn a_cancelled_forget_is_retried_without_a_restart() {
    let (mut host, dir) = started().await;
    let lines = [forget_line(ID, "FRIEND-0002", "block"), cancel_line(ID)];
    host.raw(&lines.join("\n")).await;
    host.settle().await;
    advance(5).await;
    assert_eq!(role_of(&host, &host.friend).await, None);
    assert!(stored(dir.path()).is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_forget_right_before_shutdown_is_made_after_a_restart() {
    let (mut host, dir) = started().await;
    // It cannot finish while the sidecar winds down.
    let _held = host.spy.hold_snapshots();
    let shutdown = json!({"jsonrpc": "2.0", "method": "shutdown"});
    let lines = [
        forget_line(ID, "FRIEND-0002", "block"),
        shutdown.to_string(),
    ];
    host.raw(&lines.join("\n")).await;
    host.closed().await;
    removed_after_a_restart(host, &dir, false).await;
}

#[tokio::test(start_paused = true)]
async fn a_forget_dropped_while_it_reads_the_daemon_is_made_after_a_restart() {
    for cancelled in [true, false] {
        let (mut host, dir) = started().await;
        let _held = host.spy.hold_snapshots();
        host.raw(&forget_line(ID, "FRIEND-0002", "block")).await;
        host.settle().await;
        assert_eq!(host.spy.removal_calls(), (1, 0));
        if cancelled {
            host.raw(&cancel_line(ID)).await;
            host.settle().await;
        }
        removed_after_a_restart(host, &dir, true).await;
    }
}

#[tokio::test(start_paused = true)]
async fn a_removal_cancelled_at_the_daemon_call_is_made_after_a_restart() {
    let (mut host, dir) = started().await;
    let _held = host.spy.hold_removes();
    host.raw(&forget_line(ID, "FRIEND-0002", "remove")).await;
    host.settle().await;
    host.raw(&cancel_line(ID)).await;
    host.settle().await;
    host.shutdown().await.unwrap();
    assert_eq!(role_of(&host, &host.friend).await, Some(Role::restricted()));
    host.restart();
    host.started().await;
    assert_eq!(role_of(&host, &host.friend).await, None);
    assert!(stored(dir.path()).is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_forget_dropped_while_it_waits_for_the_peer_lock_is_made_after_a_restart() {
    for cancelled in [true, false] {
        let (mut host, dir) = started().await;
        host.net.pair(&host.me, &host.friend2);
        let _held = host.spy.hold_removes();
        // This one holds the lock at its removal.
        let first = forget_line(ID + 1, "FRIENDTWO-0003", "block");
        host.raw(&first).await;
        host.settle().await;
        host.raw(&forget_line(ID, "FRIEND-0002", "block")).await;
        host.settle().await;
        assert_eq!(host.spy.removal_calls(), (1, 1), "the second one waits");
        friend_is_recorded(&dir);
        if cancelled {
            host.raw(&cancel_line(ID)).await;
            host.settle().await;
        }
        removed_after_a_restart(host, &dir, true).await;
    }
}

/// Sends that never end: `count` requests to a friend that does not acknowledge.
async fn fill(host: &mut HostSim, count: usize) -> Events {
    host.net.pair(&host.me, &host.friend2);
    let events = host.listen(&host.friend2).await;
    host.net.set_never_acks(&host.friend2, true);
    for _ in 0..count {
        let params = send_params(&["FRIENDTWO-0003"], "aGk=", None);
        host.send_request("friend.send", params).await;
    }
    host.settle().await;
    events
}

#[tokio::test(start_paused = true)]
async fn a_forget_dropped_while_it_waits_for_a_slot_is_made_after_a_restart() {
    for cancelled in [true, false] {
        let (mut host, dir) = started().await;
        let _events = fill(&mut host, MAX_IN_FLIGHT).await;
        host.raw(&forget_line(ID, "FRIEND-0002", "block")).await;
        host.settle().await;
        assert!(answer(&host, ID).is_none());
        assert_eq!(host.spy.removal_calls(), (0, 0), "it waits for a slot");
        if cancelled {
            host.raw(&cancel_line(ID)).await;
            host.settle().await;
        }
        removed_after_a_restart(host, &dir, true).await;
    }
}

#[tokio::test(start_paused = true)]
async fn a_forget_refused_as_busy_is_still_recorded_and_made() {
    for restart in [true, false] {
        let (mut host, dir) = started().await;
        let _events = fill(&mut host, MAX_IN_FLIGHT + MAX_WAITING).await;
        host.raw(&forget_line(ID, "FRIEND-0002", "block")).await;
        host.settle().await;
        let refused = answer(&host, ID).expect("refused at once");
        assert_eq!(refused["error"]["data"]["code"], "friends.busy");
        assert_eq!(host.spy.removal_calls(), (0, 0));
        friend_is_recorded(&dir);
        if restart {
            removed_after_a_restart(host, &dir, true).await;
        } else {
            advance(5).await;
            assert_eq!(role_of(&host, &host.friend).await, None);
            assert!(stored(dir.path()).is_empty());
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_dropped_forget_of_an_own_device_removes_nothing() {
    let (mut host, dir) = started().await;
    let lines = [forget_line(ID, "OWN-0004", "block"), cancel_line(ID)];
    host.raw(&lines.join("\n")).await;
    host.settle().await;
    assert_eq!(stored(dir.path()).len(), 1);
    host.shutdown().await.unwrap();
    host.restart();
    host.started().await;
    assert!(stored(dir.path()).is_empty());
    assert_eq!(role_of(&host, &host.own).await, Some(Role::full()));
    assert_eq!(host.spy.removal_calls().1, 0);
}

#[tokio::test(start_paused = true)]
async fn a_dropped_removal_does_not_weaken_a_dropped_block() {
    let (mut host, dir) = started().await;
    let lines = [
        forget_line(ID, "FRIEND-0002", "block"),
        cancel_line(ID),
        forget_line(ID + 1, "FRIEND-0002", "remove"),
        cancel_line(ID + 1),
    ];
    host.raw(&lines.join("\n")).await;
    host.settle().await;
    removed_after_a_restart(host, &dir, true).await;
}

#[tokio::test(start_paused = true)]
async fn a_dropped_removal_still_waits_for_the_queued_messages() {
    let (mut host, dir) = started().await;
    host.net.set_online(&host.friend, false);
    let params = send_params(&["FRIEND-0002"], "aGk=", Some(3600));
    host.request("friend.send", params).await;
    let lines = [forget_line(ID, "FRIEND-0002", "remove"), cancel_line(ID)];
    host.raw(&lines.join("\n")).await;
    host.settle().await;
    host.shutdown().await.unwrap();
    host.restart();
    host.started().await;
    assert_eq!(role_of(&host, &host.friend).await, Some(Role::restricted()));
    let _inbox = host.listen(&host.friend).await;
    host.net.set_online(&host.friend, true);
    host.settle().await;
    assert_eq!(role_of(&host, &host.friend).await, None);
    assert!(stored(dir.path()).is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_waiting_forget_is_not_taken_by_a_retry() {
    let (mut host, dir) = started().await;
    let _events = fill(&mut host, MAX_IN_FLIGHT).await;
    host.raw(&forget_line(ID, "FRIEND-0002", "block")).await;
    host.settle().await;
    // Past the retry time of its record (5 s), with every slot busy until the sends give up (10 s).
    advance(6).await;
    assert_eq!(host.spy.removal_calls(), (0, 0));
    let answered = host.response(ID).await;
    assert_eq!(answered["result"], json!({ "removed": true }));
    assert!(stored(dir.path()).is_empty());
}
