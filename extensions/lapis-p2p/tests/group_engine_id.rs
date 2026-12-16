//! `engineDeviceId` in heads, and the per-member view: engine id, `lastPullAt`, head seq and
//! the state ok, behind, offline or stuck.

mod support;

use std::time::Duration;

use lapis_p2p::group::{GroupConfig, GroupStore, Limits, MemberState, MemberView};
use serde_json::Value;
use support::group_world::{engine_id, test_limits, World, IDS};

const A: &str = IDS[0];
const B: &str = IDS[1];

fn view(w: &mut World, i: usize) -> MemberView {
    w.store(i).status().members[0].clone()
}

/// Opens device `i` again with another engine device id.
fn reopen_with(w: &mut World, i: usize, engine: Option<&str>) {
    w.devs[i].store = None;
    let node = w.devs[i].node.clone();
    let events = node.events();
    let cfg = GroupConfig {
        engine_device_id: engine.map(str::to_owned),
        ..w.config(i)
    };
    let store = GroupStore::open(cfg, Box::new(node), events, w.clock.clone()).unwrap();
    w.devs[i].store = Some(store);
}

fn newest_head(w: &World, i: usize) -> Value {
    let dir = w.data(i).join("group/share/heads");
    let mut names: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    names.sort();
    serde_json::from_slice(&std::fs::read(names.last().unwrap()).unwrap()).unwrap()
}

#[test]
fn heads_carry_the_engine_device_id_and_members_report_it() {
    let mut w = World::new(2, test_limits());
    assert_eq!(view(&mut w, 1).last_pull_at_ms, None);
    w.store(0).push_ops("a-1", b"one").unwrap();
    assert_eq!(newest_head(&w, 0)["engineDeviceId"], engine_id(0));
    w.settle(30);
    let v = view(&mut w, 1);
    assert_eq!(v.device_id, A);
    assert_eq!(v.engine_device_id.as_deref(), Some(engine_id(0).as_str()));
    assert!(v.last_pull_at_ms.is_some_and(|t| t > 1_700_000_000_000));
    assert_eq!(
        (v.head_seq, v.fetched_seq, v.state),
        (1, 1, MemberState::Ok)
    );
    let on_disk = std::fs::read(w.data(1).join("group/peers").join(A).join("state.json")).unwrap();
    let on_disk: Value = serde_json::from_slice(&on_disk).unwrap();
    assert_eq!(on_disk["engineDeviceId"], engine_id(0));
    assert!(on_disk["lastPullAtMs"].is_u64());
}

#[test]
fn heads_without_or_with_an_invalid_engine_id_are_admitted() {
    let mut w = World::new(2, test_limits());
    reopen_with(&mut w, 0, None);
    w.store(0).push_ops("a-1", b"one").unwrap();
    assert!(newest_head(&w, 0).get("engineDeviceId").is_none());
    w.settle(30);
    let v = view(&mut w, 1);
    assert_eq!((v.head_seq, v.engine_device_id), (1, None));

    reopen_with(&mut w, 0, Some("Not-A-Uuid"));
    w.store(0).push_ops("a-2", b"two").unwrap();
    w.settle(30);
    let v = view(&mut w, 1);
    assert_eq!((v.head_seq, v.fetched_seq), (2, 2));
    assert_eq!(v.engine_device_id, None);
    assert_eq!(w.store(1).pull_ops(None).unwrap().batches.len(), 2);
}

#[test]
fn member_states_follow_fetching_links_and_hints() {
    let limits = Limits {
        max_ops_per_pass: 1,
        ..test_limits()
    };
    let mut w = World::new(2, limits);
    for s in 1..=3 {
        w.store(0).push_ops(&format!("a-{s}"), b"op").unwrap();
    }
    let mut saw_behind = false;
    for _ in 0..30 {
        w.store(0).pass().unwrap();
        w.store(1).pass().unwrap();
        let v = view(&mut w, 1);
        saw_behind |= v.state == MemberState::Behind && v.head_seq > v.fetched_seq;
        if v.fetched_seq == 3 {
            break;
        }
    }
    assert!(saw_behind, "B was never behind A");
    assert_eq!(view(&mut w, 1).state, MemberState::Ok);

    w.mesh.link(A, B, false);
    let v = view(&mut w, 1);
    assert_eq!((v.online, v.state), (false, MemberState::Offline));
    w.mesh.link(A, B, true);
    assert_eq!(view(&mut w, 1).state, MemberState::Ok);

    w.mesh.trust(B, A, "restricted"); // B stops auto-accepting A's hints
    w.store(0).push_ops("a-4", b"op").unwrap();
    w.clock.advance(Duration::from_secs(6));
    let v = view(&mut w, 0);
    assert_eq!((v.device_id.as_str(), v.state), (B, MemberState::Stuck));
}
