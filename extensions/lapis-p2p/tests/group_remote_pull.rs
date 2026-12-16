//! `GroupRemote::push` and `pull_page`: idempotent pushes, pages by ops and bytes, cursors
//! advanced only over taken batches, skipped batches and expired cursors.

mod support;

use lapis_p2p::group::{GroupErrorCode, RemoteEvent, RemoteFailure};
use support::group_world::test_limits;
use support::remote_world::{batch, batch_id, RemoteWorld, RID};

fn ops_files(w: &RemoteWorld, i: usize) -> usize {
    std::fs::read_dir(w.group(i).join("share/ops"))
        .unwrap()
        .count()
}

/// A pushes three batches of two ops each; B fetches them.
fn three_batches() -> RemoteWorld {
    let mut w = RemoteWorld::new(2, test_limits());
    for n in 1..=3 {
        let text = batch(&format!("b{n}"), 2);
        assert_eq!(w.remote(0).push(RID, &batch_id(n), &text, 2), Ok(2));
    }
    w.run(8);
    w
}

#[test]
fn pushes_are_idempotent_and_checked() {
    let mut w = RemoteWorld::new(1, test_limits());
    let text = batch("x", 3);
    assert_eq!(w.remote(0).push(RID, &batch_id(1), &text, 3), Ok(3));
    assert_eq!(w.remote(0).push(RID, &batch_id(1), &text, 3), Ok(3));
    assert_eq!(ops_files(&w, 0), 1, "a repeat writes no new seq");
    assert_eq!(w.remote(0).push(RID, &batch_id(2), "[]", 0), Ok(0));
    assert_eq!(ops_files(&w, 0), 1, "an empty batch writes nothing");
    for bad in ["7F9C0000-0000-4000-8000-000000000001", "batch-1", ""] {
        match w.remote(0).push(RID, bad, &text, 3) {
            Err(RemoteFailure::Group(e)) => assert_eq!(e.code, GroupErrorCode::BadRequest),
            other => panic!("{bad}: {other:?}"),
        }
    }
    let big = format!("[\"{}\"]", "x".repeat(17 << 20));
    match w.remote(0).push(RID, &batch_id(3), &big, 1) {
        Err(RemoteFailure::Group(e)) => assert_eq!(e.code, GroupErrorCode::BadRequest),
        other => panic!("{other:?}"),
    }
}

#[test]
fn pages_are_cut_by_op_limit_at_batch_boundaries() {
    let mut w = three_batches();
    let first = w.remote(1).pull_page(RID, None, 3, 1 << 20).unwrap();
    assert_eq!((first.batches.len(), first.ops, first.more), (1, 2, true));
    assert_eq!(first.batches[0], batch("b1", 2));
    let again = w.remote(1).pull_page(RID, None, 3, 1 << 20).unwrap();
    assert_eq!(
        again.cursor, first.cursor,
        "an untaken batch is not consumed"
    );
    let second = w
        .remote(1)
        .pull_page(RID, Some(&first.cursor), 4, 1 << 20)
        .unwrap();
    assert_eq!(
        (second.batches.len(), second.ops, second.more),
        (2, 4, false)
    );
    assert_eq!(second.batches[1], batch("b3", 2));
    let empty = w
        .remote(1)
        .pull_page(RID, Some(&second.cursor), 4, 1 << 20)
        .unwrap();
    assert!(empty.batches.is_empty() && !empty.more);
    // A limit of 1 still takes one whole batch.
    let one = w.remote(1).pull_page(RID, None, 1, 1 << 20).unwrap();
    assert_eq!((one.batches.len(), one.more), (1, true));
}

#[test]
fn pages_are_cut_by_bytes() {
    let mut w = three_batches();
    let len = batch("b1", 2).len();
    let page = w.remote(1).pull_page(RID, None, 2000, len + 1).unwrap();
    assert_eq!((page.batches.len(), page.more), (1, true));
    let all = w.remote(1).pull_page(RID, None, 2000, 3 * len).unwrap();
    assert_eq!((all.batches.len(), all.more), (3, false));
}

#[test]
fn a_batch_that_is_not_an_array_is_skipped_and_logged() {
    let mut w = RemoteWorld::new(2, test_limits());
    w.remote(0)
        .push(RID, &batch_id(1), "{\"not\":1}", 1)
        .unwrap();
    w.remote(0)
        .push(RID, &batch_id(2), &batch("ok", 1), 1)
        .unwrap();
    w.run(8);
    let page = w.remote(1).pull_page(RID, None, 2000, 1 << 20).unwrap();
    assert_eq!(page.skipped, [(w.id(0).to_owned(), 1)]);
    assert_eq!(page.batches, [batch("ok", 1)]);
    let next = w
        .remote(1)
        .pull_page(RID, Some(&page.cursor), 2000, 1 << 20)
        .unwrap();
    assert!(next.batches.is_empty() && next.skipped.is_empty());
    let events = w.run(3);
    let logs: Vec<&String> = events[1]
        .iter()
        .filter_map(|e| match e {
            RemoteEvent::Log(line) => Some(line),
            _ => None,
        })
        .collect();
    assert!(
        logs.iter().any(|l| l.contains("skipped op batch 1")),
        "{logs:?}"
    );
}

#[test]
fn empty_garbage_and_foreign_cursors_are_expired() {
    let mut w = RemoteWorld::new(1, test_limits());
    for bad in ["", "b:000001", r#"{"v":2,"heads":{}}"#] {
        assert_eq!(
            w.remote(0).pull_page(RID, Some(bad), 10, 1 << 20),
            Err(RemoteFailure::CursorExpired),
            "{bad}"
        );
    }
    let start = w.remote(0).pull_page(RID, None, 10, 1 << 20).unwrap();
    assert!(!start.cursor.is_empty() && !start.more);
}
