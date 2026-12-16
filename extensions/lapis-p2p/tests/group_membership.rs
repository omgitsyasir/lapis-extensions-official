//! Launcher-owned membership: members are the daemon peers with role `full` or `admin`, read
//! from `v1.peers.list` every pass; the store never pairs, sets roles or removes peers.

mod support;

use std::sync::mpsc::Receiver;

use lapis_p2p::daemon::{api, Daemon, DaemonInput, RpcError};
use lapis_p2p::group::{GroupStore, LEGACY_CONFIG_PATH};
use serde_json::{json, Value};
use support::fake_mesh::FakeNode;
use support::group_world::{test_limits, World, IDS};

const A: &str = IDS[0];
const B: &str = IDS[1];
const C: &str = IDS[2];

fn member_ids(w: &mut World, i: usize) -> Vec<String> {
    w.store(i)
        .members()
        .into_iter()
        .map(|m| m.device_id)
        .collect()
}

#[test]
fn full_and_admin_peers_are_members_and_restricted_ones_are_not() {
    let mut w = World::bare(3, test_limits());
    w.mesh.trust(A, B, "full");
    w.mesh.trust(B, A, "admin");
    w.mesh.trust(A, C, "restricted");
    w.mesh.trust(C, A, "restricted");
    w.mesh.link(A, B, true);
    w.mesh.link(A, C, true);
    w.store(0).push_ops("a-1", b"from a").unwrap();
    w.store(1).push_ops("b-1", b"from b").unwrap();
    w.settle(30);

    assert_eq!(member_ids(&mut w, 0), [B]);
    assert_eq!(member_ids(&mut w, 1), [A]);
    assert!(member_ids(&mut w, 2).is_empty());
    let roles: Vec<String> = w.store(0).members().into_iter().map(|m| m.role).collect();
    assert_eq!(roles, ["full"]);
    assert_eq!(w.store(1).members()[0].role, "admin");
    let a_got = w.store(0).pull_ops(None).unwrap();
    assert_eq!(a_got.batches.len(), 1);
    assert_eq!(a_got.batches[0].bytes, b"from b");
    assert_eq!(w.store(1).pull_ops(None).unwrap().batches.len(), 1);
    let to_c = w.mesh.calls_of(A, "v1.transfer.send");
    assert!(to_c.iter().all(|p| p["peer"] != C), "{to_c:?}");
    assert!(w.mesh.pull_log(C).is_empty());
}

fn held_pull(w: &mut World) -> std::path::PathBuf {
    w.mesh.hold_pulls(A, true);
    w.store(0).push_ops("b1", b"one").unwrap();
    w.store(1).pass().unwrap(); // reads the hint, starts the head pull (held)
    let st = w.store(1).status();
    assert_eq!(st.members[0].pending_pulls, 1);
    let peer_dir = w.data(1).join("group").join("peers").join(A);
    assert!(peer_dir.exists());
    peer_dir
}

#[test]
fn a_demoted_member_is_dropped_at_the_next_pass() {
    let mut w = World::new(2, test_limits());
    let peer_dir = held_pull(&mut w);
    w.mesh.trust(B, A, "restricted");
    w.store(1).pass().unwrap();
    assert!(w.store(1).members().is_empty());
    assert_eq!(w.mesh.calls_of(B, "v1.transfer.cancel").len(), 1);
    assert!(!peer_dir.exists());
    assert!(w.store(1).status().members.is_empty());
    // Promoted again (by the host): a member again, starting over.
    w.mesh.trust(B, A, "full");
    w.mesh.hold_pulls(A, false);
    w.store(0).push_ops("b2", b"two").unwrap();
    w.settle(30);
    assert_eq!(member_ids(&mut w, 1), [A]);
    assert_eq!(w.store(1).pull_ops(None).unwrap().batches.len(), 2);
}

#[test]
fn a_removed_peer_is_dropped_and_a_failed_list_keeps_members() {
    let mut w = World::new(2, test_limits());
    let peer_dir = held_pull(&mut w);
    w.mesh.fail_next_list(B);
    assert!(w.store(1).pass().is_err());
    assert_eq!(member_ids(&mut w, 1), [A], "a failed list changes nothing");
    assert!(peer_dir.exists());
    w.mesh.untrust(B, A);
    w.store(1).pass().unwrap();
    assert!(w.store(1).members().is_empty());
    assert!(!peer_dir.exists());
    assert_eq!(w.mesh.calls_of(B, "v1.transfer.cancel").len(), 1);
}

#[test]
fn the_store_never_pairs_sets_roles_or_removes_peers() {
    let mut w = World::new(3, test_limits());
    w.store(0).push_ops("x-1", b"x").unwrap();
    w.settle(30);
    for id in IDS {
        for (method, _) in w.mesh.calls(id) {
            assert!(
                !method.starts_with("v1.pair.")
                    && !matches!(
                        method.as_str(),
                        "v1.peer.role" | "v1.peer.set" | "v1.peers.remove"
                    ),
                "{id} called {method}"
            );
        }
        let sets = w.mesh.calls_of(id, "v1.config.set");
        assert!(sets.iter().all(|p| p["path"] == "shares.-"), "{sets:?}");
    }
}

#[test]
fn a_leftover_member_record_is_deleted_on_open() {
    let mut w = World::bare(1, test_limits());
    let record = json!({"v":1,"members":[{"deviceId":"DEVB-BBBB"}]});
    api::config_set(&w.devs[0].node, LEGACY_CONFIG_PATH, &record).unwrap();
    w.reopen(0);
    assert_eq!(
        w.mesh.calls_of(A, "v1.config.unset"),
        [json!({"path": LEGACY_CONFIG_PATH})]
    );
    assert!(api::config_get(&w.devs[0].node, Some(LEGACY_CONFIG_PATH)).is_err());
    assert!(w.store(0).status().notes.is_empty());
    w.reopen(0);
    assert_eq!(w.mesh.calls_of(A, "v1.config.unset").len(), 1);
}

/// The fake daemon, except that `v1.config.unset` fails.
struct NoUnset(FakeNode);

impl Daemon for NoUnset {
    fn call(&self, method: &str, params: Value) -> Result<Value, RpcError> {
        if method == "v1.config.unset" {
            return Err(RpcError::Rpc {
                code: -32603,
                message: "read-only".into(),
            });
        }
        self.0.call(method, params)
    }
}

#[test]
fn a_failing_record_delete_is_only_a_note() {
    let w = World::bare(1, test_limits());
    let node = w.devs[0].node.clone();
    api::config_set(&node, LEGACY_CONFIG_PATH, &json!({"v":1})).unwrap();
    let events: Receiver<DaemonInput> = node.events();
    let mut store = GroupStore::open(
        w.config(0),
        Box::new(NoUnset(node)),
        events,
        w.clock.clone(),
    )
    .unwrap();
    let notes = store.status().notes;
    assert!(
        notes.iter().any(|n| n.contains("could not be deleted")),
        "{notes:?}"
    );
}

#[test]
fn non_member_hints_are_left_alone() {
    let mut w = World::new(2, test_limits());
    let stray = w.recv(1).join("lapis-sync-DEVC-CCCC-7.json");
    std::fs::create_dir_all(w.recv(1)).unwrap();
    std::fs::write(&stray, br#"{"v":1,"deviceId":"DEVC-CCCC","seq":7}"#).unwrap();
    let report = w.store(1).pass().unwrap();
    assert_eq!(report.hints_seen, 0);
    assert!(stray.exists());
    assert!(w.mesh.pull_log(B).is_empty());
}

#[test]
fn invalid_member_ids_are_skipped_with_a_note() {
    let mut w = World::bare(1, test_limits());
    w.mesh.trust(A, B, "full");
    w.mesh.trust(A, "../../evil", "full");
    w.reopen(0);
    assert_eq!(member_ids(&mut w, 0), [B]);
    let st = w.store(0).status();
    assert!(
        st.notes.iter().any(|n| n.contains("skipped")),
        "{:?}",
        st.notes
    );
    assert!(!w.data(0).join("group/peers/../../evil").exists());
}
