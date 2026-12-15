use super::*;
use crate::group::peer_state::PendingPull;

fn entry(seq: u64) -> OpEntry {
    OpEntry {
        seq,
        batch_id: format!("b{seq}"),
        size: 1,
        blake3: "a".repeat(64),
    }
}

fn online(secs: u64) -> PeerView {
    PeerView {
        online: true,
        now: Duration::from_secs(secs),
    }
}

fn pulls(steps: &[Step]) -> Vec<PullKind> {
    steps
        .iter()
        .filter_map(|s| match s {
            Step::Pull(k) => Some(k.clone()),
            Step::Cancel { .. } => None,
        })
        .collect()
}

fn state() -> PeerState {
    PeerState::new("DEVA-AAAA")
}

#[test]
fn head_is_pulled_first() {
    let mut st = state();
    st.hint_max = 3;
    let steps = plan(&st, &online(0), &Limits::default(), &|s| Some(entry(s)));
    assert_eq!(steps, [Step::Pull(PullKind::Head { seq: 3 })]);
}

#[test]
fn pages_before_ops_when_behind() {
    let mut st = state();
    st.known_head = 2 * INDEX_PAGE + 2;
    st.pages = 2;
    let tail = |s: u64| (s > 2 * INDEX_PAGE).then(|| entry(s));
    let got = pulls(&plan(&st, &online(0), &Limits::default(), &tail));
    assert_eq!(
        got,
        [PullKind::Index { page: 0 }, PullKind::Index { page: 1 }]
    );
    let limits = Limits {
        max_inflight_per_peer: 1,
        ..Limits::default()
    };
    assert_eq!(pulls(&plan(&st, &online(0), &limits, &tail)).len(), 1);
}

#[test]
fn inflight_cap_counts_pending() {
    let mut st = state();
    st.known_head = 10;
    for seq in 1..=3 {
        st.pending.push(PendingPull {
            id: format!("t{seq}"),
            kind: PullKind::Op {
                seq,
                batch_id: format!("b{seq}"),
            },
            started_at_ms: Some(0),
        });
    }
    let got = pulls(&plan(&st, &online(1), &Limits::default(), &|s| {
        Some(entry(s))
    }));
    assert_eq!(
        got,
        [PullKind::Op {
            seq: 4,
            batch_id: "b4".into()
        }]
    );
}

#[test]
fn stale_pulls_are_cancelled_and_offline_only_cancels() {
    let mut st = state();
    st.hint_max = 5;
    st.pending.push(PendingPull {
        id: "old".into(),
        kind: PullKind::Head { seq: 5 },
        started_at_ms: Some(1000),
    });
    let limits = Limits::default();
    assert!(plan(&st, &online(100), &limits, &|_| None).is_empty());
    let steps = plan(&st, &online(122), &limits, &|_| None);
    assert_eq!(steps[0], Step::Cancel { id: "old".into() });
    assert_eq!(pulls(&steps), [PullKind::Head { seq: 5 }]);
    let offline = PeerView {
        online: false,
        now: Duration::from_secs(122),
    };
    assert_eq!(
        plan(&st, &offline, &limits, &|_| None),
        [Step::Cancel { id: "old".into() }]
    );
    st.pending.clear();
    assert!(plan(&st, &offline, &limits, &|_| None).is_empty());
}

#[test]
fn share_unavailable_head_resets_the_hint() {
    let mut st = state();
    st.known_head = 2;
    st.hint_max = 9;
    st.pending.push(PendingPull {
        id: "h".into(),
        kind: PullKind::Head { seq: 9 },
        started_at_ms: None,
    });
    assert_eq!(on_outcome(&mut st, "nope", &Outcome::Completed), None);
    let kind = on_outcome(&mut st, "h", &Outcome::ShareUnavailable);
    assert_eq!(kind, Some(PullKind::Head { seq: 9 }));
    assert_eq!(st.hint_max, 2);
    assert!(st.pending.is_empty());
}

#[test]
fn fetched_seq_advances_only_contiguously() {
    let mut st = state();
    st.arrived.extend([2, 3, 5]);
    assert!(admissible(&st, 10).is_empty());
    assert!(!admitted(&mut st, 3));
    assert_eq!(st.fetched_seq, 0);
    st.arrived.extend([1, 3]);
    assert_eq!(admissible(&st, 10), [1, 2, 3]);
    assert_eq!(admissible(&st, 2), [1, 2]);
    for seq in admissible(&st, 10) {
        assert!(admitted(&mut st, seq));
    }
    assert_eq!(st.fetched_seq, 3);
    assert_eq!(st.arrived.iter().copied().collect::<Vec<_>>(), [5]);
}

#[test]
fn blob_index_deltas_one_at_a_time_and_arrived_ops_skipped() {
    let mut st = state();
    st.known_head = 3;
    st.head_blob_index = 2;
    st.arrived.insert(1);
    let got = pulls(&plan(&st, &online(0), &Limits::default(), &|s| {
        Some(entry(s))
    }));
    assert_eq!(got[0], PullKind::BlobIdx { n: 1 });
    assert_eq!(
        got[1],
        PullKind::Op {
            seq: 2,
            batch_id: "b2".into()
        }
    );
}

#[test]
fn a_missing_head_keeps_newer_hints() {
    let mut st = state();
    st.known_head = 2;
    for seq in [9, 5, 7] {
        st.note_hint(seq);
    }
    assert_eq!(st.hint_max, 9);
    st.pending.push(PendingPull {
        id: "h".into(),
        kind: PullKind::Head { seq: 9 },
        started_at_ms: None,
    });
    on_outcome(&mut st, "h", &Outcome::ShareUnavailable);
    assert_eq!(st.hint_max, 7, "falls back to the next newest hint");
    st.drop_hint(7);
    st.drop_hint(5);
    assert_eq!(st.hint_max, 2);
    st.note_hint(1);
    assert_eq!(st.hint_max, 2, "old hints are ignored");
}
