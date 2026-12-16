//! `GroupRemote` blobs: parked `getBlob` answered from `tick`, unavailable versus not found,
//! the deadline, cancel, and `putBlob` checks.

mod support;

use std::path::PathBuf;
use std::time::Duration;

use lapis_p2p::group::{GetOutcome, GroupErrorCode, Limits, RemoteEvent, RemoteFailure};
use support::group_world::{blake3_hex, test_limits};
use support::remote_world::{batch, batch_id, RemoteWorld, RID};

const CONTENT: &[u8] = b"blob bytes of device A";

/// A publishes one op and one blob; B has read A's blob index. Returns the hash.
fn published(limits: Limits) -> (RemoteWorld, String) {
    let mut w = RemoteWorld::new(2, limits);
    let hash = blake3_hex(CONTENT);
    let src = w.devs[0].data.path().join("up.bin");
    std::fs::write(&src, CONTENT).unwrap();
    w.remote(0)
        .put(RID, &hash, CONTENT.len() as u64, &src)
        .unwrap();
    w.remote(0)
        .push(RID, &batch_id(1), &batch("a", 1), 1)
        .unwrap();
    w.run(8);
    let present = w.remote(1).has(RID, std::slice::from_ref(&hash)).unwrap();
    assert_eq!(present, std::slice::from_ref(&hash));
    (w, hash)
}

fn down(w: &RemoteWorld, name: &str) -> PathBuf {
    w.devs[1]
        .data
        .path()
        .join("staging")
        .join("down")
        .join(name)
}

fn done(events: &[RemoteEvent]) -> Vec<(u64, Result<u64, RemoteFailure>)> {
    events
        .iter()
        .filter_map(|e| match e {
            RemoteEvent::BlobDone { request, result } => Some((*request, result.clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn a_parked_get_completes_after_passes() {
    let (mut w, hash) = published(test_limits());
    let path = down(&w, &hash);
    assert_eq!(w.remote(1).get(7, RID, &hash, &path), GetOutcome::Parked);
    assert!(w.remote(1).has_parked());
    let events = w.run(6);
    assert_eq!(done(&events[1]), [(7, Ok(CONTENT.len() as u64))]);
    assert_eq!(std::fs::read(&path).unwrap(), CONTENT);
    // Now held: answered at once.
    let again = down(&w, "again");
    assert_eq!(
        w.remote(1).get(8, RID, &hash, &again),
        GetOutcome::Done(CONTENT.len() as u64)
    );
}

#[test]
fn offline_holders_make_a_blob_unavailable() {
    let (mut w, hash) = published(test_limits());
    w.mesh.link(
        w.id(0).to_owned().as_str(),
        w.id(1).to_owned().as_str(),
        false,
    );
    let path = down(&w, &hash);
    match w.remote(1).get(1, RID, &hash, &path) {
        GetOutcome::Failed(RemoteFailure::BlobUnavailable(_)) => {}
        other => panic!("{other:?}"),
    }
    assert!(!path.exists());
}

#[test]
fn an_unknown_blob_is_not_found_only_when_every_index_is_read() {
    let (mut w, _) = published(test_limits());
    let unknown = "c".repeat(64);
    let path = down(&w, &unknown);
    match w.remote(1).get(1, RID, &unknown, &path) {
        GetOutcome::Failed(RemoteFailure::BlobNotFound(_)) => {}
        other => panic!("{other:?}"),
    }
    let (a, b) = (w.id(0).to_owned(), w.id(1).to_owned());
    w.mesh.link(&a, &b, false);
    match w.remote(1).get(2, RID, &unknown, &path) {
        GetOutcome::Failed(RemoteFailure::BlobUnavailable(_)) => {}
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_parked_get_times_out_and_a_cancelled_one_is_dropped() {
    let (mut w, hash) = published(test_limits());
    let a = w.id(0).to_owned();
    w.mesh.hold_pulls(&a, true);
    let late = down(&w, "late");
    let dropped = down(&w, "dropped");
    assert_eq!(w.remote(1).get(1, RID, &hash, &late), GetOutcome::Parked);
    assert_eq!(w.remote(1).get(2, RID, &hash, &dropped), GetOutcome::Parked);
    assert!(w.remote(1).cancel(2));
    assert!(!w.remote(1).cancel(2));
    w.clock.advance(Duration::from_secs(601));
    let events = w.run(1);
    match done(&events[1]).as_slice() {
        [(1, Err(RemoteFailure::BlobUnavailable(m)))] => assert!(m.contains("in time"), "{m}"),
        other => panic!("{other:?}"),
    }
    w.mesh.hold_pulls(&a, false);
    let events = w.run(10);
    assert!(done(&events[1]).is_empty());
    assert!(!dropped.exists() && !late.exists());
}

#[test]
fn put_checks_size_and_cap() {
    let limits = Limits {
        max_blob_bytes: 8,
        ..test_limits()
    };
    let mut w = RemoteWorld::new(1, limits);
    let src = w.devs[0].data.path().join("f.bin");
    std::fs::write(&src, b"0123456789").unwrap();
    let hash = blake3_hex(b"0123456789");
    let code = |r: Result<_, RemoteFailure>| match r {
        Err(RemoteFailure::Group(e)) => e.code,
        other => panic!("{other:?}"),
    };
    assert_eq!(
        code(w.remote(0).put(RID, &hash, 9, &src)),
        GroupErrorCode::BadRequest
    );
    assert_eq!(
        code(w.remote(0).put(RID, &hash, 10, &src)),
        GroupErrorCode::TooLarge
    );
    let rel = PathBuf::from("f.bin");
    assert_eq!(
        code(w.remote(0).put(RID, &hash, 10, &rel)),
        GroupErrorCode::BadRequest
    );
    std::fs::write(&src, b"0123").unwrap();
    let wrong = blake3_hex(b"other");
    assert_eq!(
        code(w.remote(0).put(RID, &wrong, 4, &src)),
        GroupErrorCode::Integrity
    );
    assert!(w.remote(0).put(RID, &blake3_hex(b"0123"), 4, &src).is_ok());
}
