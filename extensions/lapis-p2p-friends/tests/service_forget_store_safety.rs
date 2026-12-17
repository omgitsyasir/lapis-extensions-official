//! The records on disk never lag behind for good: a restart does not lose a retry, and does
//! not revive a record that was ended.

mod support;

use std::path::Path;

use lapis_p2p_friends::channel::{AppChannel, RemoveError, Role};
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
    found.iter().map(ToString::to_string).collect()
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

/// The retry removes the friend while the store cannot be written; the file still has it.
async fn ended_but_not_written(dir: &Path) -> Rig {
    let rig = started(dir).await;
    *rig.spy.remove_error.lock().unwrap() = Some(RemoveError::Unavailable);
    let result = rig.service.forget_peer(forget_remove(&rig.friend)).await;
    assert!(result.is_err());
    store_broken(dir);
    *rig.spy.remove_error.lock().unwrap() = None;
    advance(5).await;
    assert_eq!(role_of(&rig, &rig.friend).await, None);
    assert_eq!(stored(dir), ["FRIEND-0002"]);
    rig
}

#[tokio::test(start_paused = true)]
async fn a_record_ended_while_the_store_cannot_be_written_is_written_later() {
    let dir = tempfile::tempdir().unwrap();
    let rig = ended_but_not_written(dir.path()).await;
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
}

#[tokio::test(start_paused = true)]
async fn stop_writes_a_record_end_that_could_not_be_written_before() {
    let dir = tempfile::tempdir().unwrap();
    let rig = ended_but_not_written(dir.path()).await;
    store_fixed(dir.path());
    assert_eq!(stored(dir.path()), ["FRIEND-0002"]);
    rig.service.stop().await;
    assert!(stored(dir.path()).is_empty());
}
