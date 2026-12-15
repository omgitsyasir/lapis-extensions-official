//! The pure pull planner: no I/O, no daemon. The driver feeds it a peer's state, whether
//! the peer is online, the monotonic time and a lookup of known op entries, and executes
//! the steps it returns.

use std::time::Duration;

use super::layout::OpEntry;
use super::peer_state::{PeerState, PullKind};
use super::{Limits, INDEX_PAGE};

/// One thing to do for a peer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Cancel { id: String },
    Pull(PullKind),
}

/// The peer as the planner sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PeerView {
    pub online: bool,
    /// Monotonic clock time.
    pub now: Duration,
}

/// How a pull ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Completed,
    /// The peer does not have the file (pruned, never written, or the hint lied).
    ShareUnavailable,
    Failed(String),
    Cancelled,
}

fn stale(started_at_ms: Option<u64>, now: Duration, limits: &Limits) -> bool {
    let since = Duration::from_millis(started_at_ms.unwrap_or(0));
    now.saturating_sub(since) > limits.stale_after
}

/// Plans the next steps for one peer, in order: cancel stale pulls; then, when online, the
/// hinted head, missing index pages, the next blob-index delta and known ops, up to
/// `max_inflight_per_peer` pending pulls.
pub fn plan(
    st: &PeerState,
    view: &PeerView,
    limits: &Limits,
    lookup: &dyn Fn(u64) -> Option<OpEntry>,
) -> Vec<Step> {
    let mut steps: Vec<Step> = st
        .pending
        .iter()
        .filter(|p| stale(p.started_at_ms, view.now, limits))
        .map(|p| Step::Cancel { id: p.id.clone() })
        .collect();
    if !view.online {
        return steps;
    }
    let live: Vec<&PullKind> = st
        .pending
        .iter()
        .filter(|p| !stale(p.started_at_ms, view.now, limits))
        .map(|p| &p.kind)
        .collect();
    let mut room = limits.max_inflight_per_peer.saturating_sub(live.len());
    let head_pending = live.iter().any(|k| matches!(k, PullKind::Head { .. }));
    let mut want = |kind: PullKind, steps: &mut Vec<Step>| {
        if room > 0 && !live.contains(&&kind) {
            room -= 1;
            steps.push(Step::Pull(kind));
        }
        room > 0
    };

    if st.hint_max > st.known_head
        && !head_pending
        && !want(PullKind::Head { seq: st.hint_max }, &mut steps)
    {
        return steps;
    }
    let first_page = st.fetched_seq / INDEX_PAGE;
    for page in first_page..st.pages {
        if lookup(page * INDEX_PAGE + 1).is_none() && !want(PullKind::Index { page }, &mut steps) {
            return steps;
        }
    }
    if st.blob_index_fetched < st.head_blob_index {
        let n = st.blob_index_fetched + 1;
        if !want(PullKind::BlobIdx { n }, &mut steps) {
            return steps;
        }
    }
    for seq in st.fetched_seq + 1..=st.known_head {
        if st.arrived.contains(&seq) {
            continue;
        }
        let Some(entry) = lookup(seq) else {
            break;
        };
        let kind = PullKind::Op {
            seq,
            batch_id: entry.batch_id,
        };
        if !want(kind, &mut steps) {
            break;
        }
    }
    steps
}

/// Removes the pull `id`; returns its kind when it was ours. A head the peer does not have
/// drops that hint; `hint_max` falls back to the newest other hint (or `known_head`).
pub fn on_outcome(st: &mut PeerState, id: &str, outcome: &Outcome) -> Option<PullKind> {
    let at = st.pending.iter().position(|p| p.id == id)?;
    let pull = st.pending.remove(at);
    if let (Outcome::ShareUnavailable, PullKind::Head { seq }) = (outcome, &pull.kind) {
        st.drop_hint(*seq);
    }
    Some(pull.kind)
}

/// Records an arrived op; returns the seqs now admissible in order (contiguous from
/// `fetched_seq + 1`), at most `cap`.
pub fn admissible(st: &PeerState, cap: usize) -> Vec<u64> {
    let mut out = Vec::new();
    let mut next = st.fetched_seq + 1;
    while out.len() < cap && st.arrived.contains(&next) {
        out.push(next);
        next += 1;
    }
    out
}

/// Marks `seq` admitted; only the next contiguous seq moves the cursor.
pub fn admitted(st: &mut PeerState, seq: u64) -> bool {
    st.arrived.remove(&seq);
    if seq == st.fetched_seq + 1 {
        st.fetched_seq = seq;
        true
    } else {
        false
    }
}

#[cfg(test)]
#[path = "engine_tests.rs"]
mod tests;
