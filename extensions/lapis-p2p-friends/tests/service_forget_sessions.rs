//! Recorded forgets while no session starts: the daemon answers, but refuses the topics or the
//! event subscription. The removal needs neither.

mod support;

use std::path::Path;
use std::sync::atomic::Ordering;

use lapis_p2p_friends::channel::{AppChannel, RemoveError, Role};
use lapis_p2p_friends::contract::forget::Cause;
use lapis_p2p_friends::fake::FakeNode;
use lapis_p2p_friends::service::forget_store::{self, Record, Records};
use support::rig::*;
use support::*;

async fn role_of(rig: &Rig, node: &FakeNode) -> Option<Role> {
    let peers = rig.me.peers().await.unwrap();
    let found = peers.into_iter().find(|p| &p.device_id == node.id());
    found.map(|p| p.role)
}

/// A rig, not started, whose sessions never get past the topics or the subscription.
fn broken(topics: bool, dir: Option<&Path>) -> Rig {
    let rig = Rig::with(Options {
        state_dir: dir.map(Path::to_path_buf),
        ..Options::default()
    });
    if topics {
        rig.spy.fail_topics.store(u32::MAX, Ordering::SeqCst);
    } else {
        rig.spy.fail_subscribe.store(true, Ordering::SeqCst);
    }
    rig
}

/// Second by second, so that every session and retry timer fires.
async fn run_for(seconds: u64) {
    for _ in 0..seconds {
        advance(1).await;
    }
}

fn fail_removals(rig: &Rig, fail: bool) {
    *rig.spy.remove_error.lock().unwrap() = fail.then_some(RemoveError::Unavailable);
}

#[tokio::test(start_paused = true)]
async fn a_stored_forget_is_made_although_no_session_starts() {
    for topics in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let friend = pid("FRIEND-0002");
        let records = Records::from([(friend, Record::due(Cause::Block))]);
        std::fs::create_dir_all(dir.path().join("friends")).unwrap();
        forget_store::save(dir.path(), &records).unwrap();
        let rig = broken(topics, Some(dir.path()));
        rig.service.start();
        settle().await;
        assert_eq!(role_of(&rig, &rig.friend).await, None, "{topics}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_failed_forget_is_retried_although_no_session_starts() {
    for topics in [true, false] {
        let rig = broken(topics, None);
        rig.service.start();
        settle().await;
        fail_removals(&rig, true);
        assert!(rig.service.forget_peer(forget(&rig.friend)).await.is_err());
        fail_removals(&rig, false);
        // The next session attempt after the retry time, at most 30 s apart.
        run_for(40).await;
        assert_eq!(role_of(&rig, &rig.friend).await, None, "{topics}");
    }
}

#[tokio::test(start_paused = true)]
async fn retries_keep_their_delays_while_no_session_starts() {
    let rig = broken(true, None);
    rig.service.start();
    settle().await;
    fail_removals(&rig, true);
    assert!(rig.service.forget_peer(forget(&rig.friend)).await.is_err());
    run_for(3600).await;
    // The request and about 0, 5, 35, 95, 395, 1295 and 3095 s; not one per session.
    let tries = rig.spy.removal_calls().1;
    assert!((6..=8).contains(&tries), "{tries}");
}
