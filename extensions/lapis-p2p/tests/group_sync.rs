//! Op sync between devices: hints, catch-up, bounds, restart and status.

mod support;

use lapis_p2p::group::ids::parse_hint_name;
use lapis_p2p::group::{Limits, MemberState};
use support::group_world::{test_limits, World, IDS};

const A: &str = IDS[0];
const B: &str = IDS[1];
const C: &str = IDS[2];

fn push(w: &mut World, i: usize, n: u64) {
    for s in 1..=n {
        let batch = format!("{}-{s}", w.id(i).to_lowercase());
        w.store(i)
            .push_ops(&batch, format!("op {s} of {i}").as_bytes())
            .unwrap();
    }
}

/// Seqs of the hints `from` sent to `to`.
fn hints_sent(w: &World, from: &str, to: &str) -> Vec<u64> {
    w.mesh
        .calls_of(from, "v1.transfer.send")
        .iter()
        .filter(|p| p["peer"] == to)
        .filter_map(|p| {
            let path = std::path::PathBuf::from(p["path"].as_str().unwrap());
            parse_hint_name(path.file_name()?.to_str()?).map(|(_, seq)| seq)
        })
        .collect()
}

#[test]
fn three_devices_converge_in_order() {
    let mut w = World::new(3, test_limits());
    push(&mut w, 0, 5);
    push(&mut w, 1, 2);
    w.settle(50);

    let b = w.store(1).pull_ops(None).unwrap();
    let got: Vec<(&str, u64)> = b
        .batches
        .iter()
        .map(|o| (o.device_id.as_str(), o.seq))
        .collect();
    assert_eq!(got, [(A, 1), (A, 2), (A, 3), (A, 4), (A, 5)]);
    assert_eq!(b.batches[2].bytes, b"op 3 of 0");
    assert!(!b.more);
    let c = w.store(2).pull_ops(None).unwrap();
    let devices: Vec<&str> = c.batches.iter().map(|o| o.device_id.as_str()).collect();
    assert_eq!(devices, [A, A, A, A, A, B, B]);
    assert_eq!(c.batches[5].batch_id, "devb-bbbb-1");
    assert!(w
        .store(2)
        .pull_ops(Some(&c.cursor))
        .unwrap()
        .batches
        .is_empty());
    assert!(w
        .store(1)
        .pull_ops(Some(&b.cursor))
        .unwrap()
        .batches
        .is_empty());

    // Hints went to online members only and were consumed.
    let to_b = hints_sent(&w, A, B);
    assert!(
        to_b.first() == Some(&1) && to_b.last() == Some(&5),
        "{to_b:?}"
    );
    let left: Vec<_> = std::fs::read_dir(w.recv(1)).unwrap().collect();
    assert!(left.is_empty(), "hint files left in B's receive folder");
}

#[test]
fn an_offline_member_catches_up_after_connecting() {
    let mut w = World::new(3, test_limits());
    w.mesh.link(A, C, false);
    w.mesh.link(B, C, false);
    push(&mut w, 0, 3);
    w.settle(30);
    assert!(hints_sent(&w, A, C).is_empty());
    assert!(w.store(2).pull_ops(None).unwrap().batches.is_empty());
    let st = w.store(0).status();
    let c_view = st.members.iter().find(|p| p.device_id == C).unwrap();
    assert!(!c_view.online);

    w.mesh.link(A, C, true);
    w.settle(30);
    assert_eq!(hints_sent(&w, A, C), [3]);
    let got = w.store(2).pull_ops(None).unwrap();
    assert_eq!(got.batches.len(), 3);
    assert!(w
        .store(0)
        .status()
        .members
        .iter()
        .all(|p| p.online || p.device_id == B));
}

#[test]
fn one_pass_admits_at_most_max_ops_per_pass() {
    let limits = Limits {
        max_ops_per_pass: 2,
        ..test_limits()
    };
    let mut w = World::new(2, limits);
    push(&mut w, 0, 5);
    let mut total = 0;
    for _ in 0..20 {
        let report = w.store(1).pass().unwrap();
        assert!(report.ops_admitted <= 2, "{report:?}");
        total += report.ops_admitted;
        w.store(0).pass().unwrap();
    }
    assert_eq!(total, 5);
}

#[test]
fn a_restart_resumes_without_refetching() {
    let limits = Limits {
        max_ops_per_pass: 3,
        ..test_limits()
    };
    let mut w = World::new(2, limits);
    push(&mut w, 0, 6);
    let mut cursor = None;
    let mut seen = Vec::new();
    for _ in 0..10 {
        // A must pass too: its first hint names a head it has pruned since.
        w.store(0).pass().unwrap();
        let r = w.store(1).pull_ops(cursor.as_deref()).unwrap();
        seen.extend(r.batches.iter().map(|b| b.seq));
        cursor = Some(r.cursor);
        if !seen.is_empty() {
            break;
        }
    }
    assert_eq!(seen, [1, 2, 3]);
    let before = w.mesh.pull_log(B).len();
    w.reopen(1);
    w.settle(30);
    let after: Vec<String> = w.mesh.pull_log(B)[before..].to_vec();
    for share_ref in &after {
        if let Some(name) = share_ref.strip_prefix("lapis-sync/ops/") {
            let seq: u64 = name[..20].parse().unwrap();
            assert!(seq > 3, "op {seq} pulled again after the restart");
        }
    }
    let rest = w.store(1).pull_ops(cursor.as_deref()).unwrap();
    let seqs: Vec<u64> = rest.batches.iter().map(|b| b.seq).collect();
    assert_eq!(seqs, [4, 5, 6]);
}

#[test]
fn status_follows_links() {
    let mut w = World::new(2, test_limits());
    let st = w.store(0).status();
    assert_eq!(st.state, "ok");
    assert_eq!(st.transfer_directory, Some(true));
    assert!(st.members[0].online && st.members[0].role == "full");
    w.mesh.link(A, B, false);
    assert!(!w.store(0).status().members[0].online);
    w.mesh.link(A, B, true);
    assert!(w.store(0).status().members[0].online);
}

#[test]
fn heads_are_only_pulled_when_hinted() {
    let mut w = World::new(2, test_limits());
    for round in 0..4 {
        push(&mut w, 0, 1 + round);
        w.settle(30);
    }
    let hinted = hints_sent(&w, A, B);
    let heads: Vec<u64> = w
        .mesh
        .pull_log(B)
        .iter()
        .filter_map(|r| r.strip_prefix("lapis-sync/heads/"))
        .map(|n| n[..20].parse().unwrap())
        .collect();
    assert!(!heads.is_empty());
    for h in heads {
        assert!(
            hinted.contains(&h),
            "head {h} was pulled without a hint {hinted:?}"
        );
    }
}

#[test]
fn a_reopen_after_push_keeps_hinting() {
    let mut w = World::new(2, test_limits());
    w.store(0).push_ops("b1", b"one").unwrap();
    w.reopen(0); // the end event of the first hint went to the old store
    w.store(0).push_ops("b2", b"two").unwrap();
    w.store(0).push_ops("b3", b"three").unwrap();
    w.settle(30);
    let got = w.store(1).pull_ops(None).unwrap();
    let seqs: Vec<u64> = got.batches.iter().map(|b| b.seq).collect();
    assert_eq!(seqs, [1, 2, 3]);
}

#[test]
fn a_stuck_hint_marks_the_member_stuck() {
    let mut w = World::new(2, test_limits());
    w.mesh.trust(B, A, "restricted"); // B no longer auto-accepts A's pushes
    w.store(0).push_ops("b1", b"one").unwrap();
    assert_ne!(w.store(0).status().members[0].state, MemberState::Stuck);
    w.clock.advance(std::time::Duration::from_secs(6));
    let st = w.store(0).status();
    assert!(st.members[0].state == MemberState::Stuck);
    assert!(st.notes.iter().any(|n| n.contains(B)), "{:?}", st.notes);
    w.reopen(0); // still offered: stays in flight across a reopen
    w.clock.advance(std::time::Duration::from_secs(6));
    assert!(w.store(0).status().members[0].state == MemberState::Stuck);
}

#[test]
fn events_only_mode_reads_and_deletes_hints_in_the_default_folder() {
    let mut w = World::new(2, test_limits());
    let mut config = w.mesh.config(B);
    config.as_object_mut().unwrap().remove("transfer");
    w.mesh.set_config(B, config);
    w.reopen(1);
    assert_eq!(w.store(1).status().transfer_directory, Some(false));
    push(&mut w, 0, 2);
    w.settle(30);
    assert_eq!(w.store(1).pull_ops(None).unwrap().batches.len(), 2);
    let received = w.recv(1).join("received");
    let left: Vec<_> = std::fs::read_dir(&received)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert!(
        left.is_empty(),
        "hint files left in the default folder: {left:?}"
    );
}
