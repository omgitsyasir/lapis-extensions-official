//! `GroupRemote` status: not configured, offline with reconnect backoff, degraded members,
//! member detail, and the coalesced `remoteChanged` / `statusChanged` notifications.

mod support;

use std::sync::atomic::Ordering;
use std::time::Duration;

use lapis_p2p::group::{
    DaemonSource, GroupRemote, MemberState, RemoteEvent, RemoteFailure, StatusKind,
};
use support::group_world::{engine_id, test_limits};
use support::remote_world::{batch, batch_id, RemoteWorld, RID};
use support::FakeClock;

fn count(events: &[RemoteEvent], pick: fn(&RemoteEvent) -> bool) -> usize {
    events.iter().filter(|e| pick(e)).count()
}

fn is_changed(e: &RemoteEvent) -> bool {
    matches!(e, RemoteEvent::RemoteChanged(id) if id == RID)
}

fn is_status(e: &RemoteEvent) -> bool {
    matches!(e, RemoteEvent::StatusChanged(id, _) if id == RID)
}

#[test]
fn without_a_daemon_address_everything_says_not_configured() {
    let data = tempfile::tempdir().unwrap();
    let source = DaemonSource::NotConfigured("daemon.controlAddress is not set".into());
    let mut r = GroupRemote::new(
        data.path().to_owned(),
        source,
        FakeClock::new(),
        Default::default(),
        test_limits(),
    );
    r.initialize(None, &[]);
    r.configure(RID).unwrap();
    let st = r.status(RID).unwrap();
    assert_eq!(st.kind, StatusKind::NotConfigured);
    assert!(st.message.unwrap().contains("controlAddress"));
    assert!(!r.test(RID).unwrap().0);
    let not_configured = |e| matches!(e, Err(RemoteFailure::NotConfigured(_)));
    assert!(not_configured(
        r.push(RID, &batch_id(1), "[1]", 1).map(drop)
    ));
    assert!(not_configured(r.pull_page(RID, None, 1, 1).map(drop)));
    assert!(not_configured(r.has(RID, &[]).map(drop)));
    let events = r.tick();
    assert_eq!(count(&events, is_status), 1);
    assert!(r.tick().is_empty());
}

#[test]
fn an_unreachable_daemon_is_offline_and_reconnects_with_backoff() {
    let mut w = RemoteWorld::new(1, test_limits());
    w.remote(0).forget(RID);
    w.devs[0].fail.store(true, Ordering::SeqCst);
    w.remote(0).configure(RID).unwrap();
    let opens = w.devs[0].opens.clone();
    let before = opens.load(Ordering::SeqCst);
    let st = w.remote(0).status(RID).unwrap();
    assert_eq!(st.kind, StatusKind::Offline);
    assert!(st.message.unwrap().contains("cannot connect"));
    match w.remote(0).push(RID, &batch_id(1), "[1]", 1) {
        Err(RemoteFailure::Group(e)) => assert!(e.code.retryable()),
        other => panic!("{other:?}"),
    }
    w.clock.advance(Duration::from_millis(500));
    w.remote(0).tick();
    assert_eq!(
        opens.load(Ordering::SeqCst),
        before,
        "not before the 1 s backoff"
    );
    w.clock.advance(Duration::from_millis(500));
    w.remote(0).tick();
    assert_eq!(opens.load(Ordering::SeqCst), before + 1);
    w.devs[0].fail.store(false, Ordering::SeqCst);
    w.clock.advance(Duration::from_secs(1));
    w.remote(0).tick();
    assert_eq!(
        opens.load(Ordering::SeqCst),
        before + 1,
        "backoff doubled to 2 s"
    );
    w.clock.advance(Duration::from_secs(1));
    w.remote(0).tick();
    assert_eq!(w.kind(0), StatusKind::Ok);
    assert_eq!(w.remote(0).test(RID), Ok((true, None)));
}

#[test]
fn members_are_detailed_and_an_offline_one_degrades_the_status() {
    let mut w = RemoteWorld::new(3, test_limits());
    w.remote(0)
        .push(RID, &batch_id(1), &batch("a", 2), 2)
        .unwrap();
    w.run(8);
    let st = w.remote(1).status(RID).unwrap();
    assert_eq!(st.kind, StatusKind::Ok);
    let a = &st.members[0];
    assert_eq!((a.device_id.as_str(), a.role.as_str()), (w.id(0), "full"));
    assert_eq!(a.engine_device_id.as_deref(), Some(engine_id(0).as_str()));
    assert!(a.last_pull_at_ms.is_some());
    assert_eq!((a.head_seq, a.state), (1, MemberState::Ok));
    assert_eq!(w.remote(1).members(Some(RID)).unwrap().len(), 2);
    assert_eq!(w.remote(1).members(None).unwrap().len(), 2);

    let (b, c) = (w.id(1).to_owned(), w.id(2).to_owned());
    w.mesh.link(&b, &c, false);
    let st = w.remote(1).status(RID).unwrap();
    assert_eq!(st.kind, StatusKind::Degraded);
    assert_eq!(
        st.message.as_deref(),
        Some("1 of 2 devices are offline or not answering")
    );
    assert_eq!(st.members[1].state, MemberState::Offline);
}

#[test]
fn remote_changed_is_coalesced_and_status_changes_only_on_state_changes() {
    let mut w = RemoteWorld::new(2, test_limits());
    let first = w.run(4);
    assert_eq!(
        count(&first[1], is_status),
        1,
        "the first status is sent once"
    );
    assert_eq!(count(&first[1], is_changed), 0);

    for n in 1..=3 {
        w.remote(0)
            .push(RID, &batch_id(n), &batch("a", 1), 1)
            .unwrap();
    }
    let events = w.run(8);
    let changed = count(&events[1], is_changed);
    assert!((1..=2).contains(&changed), "{changed} remoteChanged");
    // A was `behind` while B fetched; the last status sent is `ok` again.
    let last = events[1].iter().rev().find_map(|e| match e {
        RemoteEvent::StatusChanged(_, v) => Some(v.members[0].state),
        _ => None,
    });
    assert!(matches!(last, None | Some(MemberState::Ok)), "{last:?}");
    assert_eq!(
        w.remote(1).pull_page(RID, None, 100, 1 << 20).unwrap().ops,
        3
    );
    let quiet = w.run(4);
    assert_eq!(count(&quiet[1], is_status), 0, "nothing changed");
    assert_eq!(count(&quiet[1], is_changed), 0);

    let (a, b) = (w.id(0).to_owned(), w.id(1).to_owned());
    w.mesh.link(&a, &b, false);
    let events = w.run(3);
    let degraded: Vec<_> = events[1]
        .iter()
        .filter_map(|e| match e {
            RemoteEvent::StatusChanged(_, v) => Some(v.kind),
            _ => None,
        })
        .collect();
    assert_eq!(degraded, [StatusKind::Degraded]);
}
