//! The records on disk never lag behind for good: a restart does not lose a retry, and does
//! not revive a record that was cancelled.

mod support;

use std::path::Path;

use lapis_p2p_friends::channel::{AppChannel, Pairing, RemoveError, Role};
use lapis_p2p_friends::contract::forget::ForgetPeerResult;
use lapis_p2p_friends::contract::pair::PairAcceptParams;
use lapis_p2p_friends::fake::FakeNode;
use lapis_p2p_friends::service::forget_store;
use support::rig::*;
use support::*;

async fn role_of(rig: &Rig, node: &FakeNode) -> Option<Role> {
    let peers = rig.me.peers().await.unwrap();
    peers
        .into_iter()
        .find(|p| &p.device_id == node.id())
        .map(|p| p.role)
}

fn stored(dir: &Path) -> Vec<String> {
    let found = forget_store::load(dir, &|line| panic!("{line}"));
    found.keys().map(ToString::to_string).collect()
}

async fn started(dir: &Path) -> Rig {
    let rig = Rig::with(Options {
        state_dir: Some(dir.to_path_buf()),
        ..Options::default()
    });
    rig.service.start();
    settle().await;
    rig
}

/// A started rig whose offline friend has a queued message and was then forgotten.
async fn held_back(dir: &Path) -> Rig {
    let rig = started(dir).await;
    rig.net.set_online(&rig.friend, false);
    rig.service
        .send(params(&[&rig.friend], b"bye", Some(3600)))
        .await
        .unwrap();
    let held = ForgetPeerResult {
        removed: false,
        deferred: true,
    };
    let result = rig
        .service
        .forget_peer(forget_remove(&rig.friend))
        .await
        .unwrap();
    assert_eq!(result, held);
    settle().await;
    rig
}

async fn pair_again(rig: &Rig) {
    let code = rig.friend.pair_start(600).await.unwrap();
    rig.service
        .pair_accept(PairAcceptParams { pairing: code })
        .await
        .unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_retry_record_survives_a_restart_and_is_tried_at_start() {
    let dir = tempfile::tempdir().unwrap();
    let mut rig = started(dir.path()).await;
    *rig.spy.remove_error.lock().unwrap() = Some(RemoveError::Unavailable);
    assert!(rig
        .service
        .forget_peer(forget_remove(&rig.friend))
        .await
        .is_err());
    rig.service.stop().await;
    assert_eq!(stored(dir.path()), ["FRIEND-0002"]);
    *rig.spy.remove_error.lock().unwrap() = None;
    // No time passes: the start of the session is enough.
    rig.restart().await;
    assert_eq!(role_of(&rig, &rig.friend).await, None);
    assert!(stored(dir.path()).is_empty());
    let lines = rig.log_lines();
    assert!(lines
        .iter()
        .any(|l| l.contains("1 unfinished forget(s) were loaded")));
}

#[tokio::test(start_paused = true)]
async fn pair_accept_itself_cancels_the_pending_record_on_disk() {
    let dir = tempfile::tempdir().unwrap();
    let mut rig = held_back(dir.path()).await;
    // Stopped: no `Paired` event is handled, so only `pair_accept` can end the record.
    rig.service.stop().await;
    pair_again(&rig).await;
    assert!(stored(dir.path()).is_empty());
    for id in rig.me.queued_ids(rig.friend.id()).await.unwrap() {
        rig.me.cancel(&id).unwrap();
    }
    rig.restart().await;
    advance(130).await;
    assert_eq!(role_of(&rig, &rig.friend).await, Some(Role::restricted()));
    // Only the removal made before pairing.
    assert_eq!(rig.spy.removal_calls().1, 1);
}

/// Cancels a held back record while the store cannot be written; the file still has it.
async fn cancelled_but_not_written(dir: &Path) -> Rig {
    let rig = held_back(dir).await;
    store_broken(dir);
    pair_again(&rig).await;
    settle().await;
    assert_eq!(stored(dir), ["FRIEND-0002"]);
    rig
}

#[tokio::test(start_paused = true)]
async fn a_cancel_whose_write_failed_is_written_by_a_later_housekeeping_pass() {
    let dir = tempfile::tempdir().unwrap();
    let rig = cancelled_but_not_written(dir.path()).await;
    // It stays broken over several tries: one line says so.
    for _ in 0..3 {
        advance(60).await;
    }
    assert_eq!(stored(dir.path()), ["FRIEND-0002"]);
    let lines = rig.log_lines();
    let said = lines.iter().filter(|l| l.contains("could not be written"));
    assert_eq!(said.count(), 1, "{lines:?}");
    store_fixed(dir.path());
    advance(60).await;
    assert!(stored(dir.path()).is_empty());
    assert_eq!(role_of(&rig, &rig.friend).await, Some(Role::restricted()));
}

#[tokio::test(start_paused = true)]
async fn stop_writes_a_cancel_that_could_not_be_written_before() {
    let dir = tempfile::tempdir().unwrap();
    let rig = cancelled_but_not_written(dir.path()).await;
    store_fixed(dir.path());
    assert_eq!(stored(dir.path()), ["FRIEND-0002"]);
    rig.service.stop().await;
    assert!(stored(dir.path()).is_empty());
}
