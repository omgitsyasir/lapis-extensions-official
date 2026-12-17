//! Unfinished forgets over a restart of the sidecar. A restart never removes a peer by another
//! way than the role check.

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

/// A started rig whose forget of the friend failed, so that its record is kept.
async fn failed(state_dir: Option<&Path>) -> Rig {
    let rig = Rig::with(Options {
        state_dir: state_dir.map(Path::to_path_buf),
        ..Options::default()
    });
    rig.service.start();
    settle().await;
    *rig.spy.remove_error.lock().unwrap() = Some(RemoveError::Unavailable);
    let result = rig.service.forget_peer(forget_remove(&rig.friend)).await;
    assert!(result.is_err());
    settle().await;
    rig
}

#[tokio::test(start_paused = true)]
async fn a_pending_peer_removed_by_someone_else_while_stopped_drops_its_record() {
    let dir = tempfile::tempdir().unwrap();
    let mut rig = failed(Some(dir.path())).await;
    rig.service.stop().await;
    rig.net.remove_peer(&rig.me, &rig.friend);
    *rig.spy.remove_error.lock().unwrap() = None;
    rig.restart().await;
    assert!(stored(dir.path()).is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_stored_record_never_removes_a_peer_that_is_not_restricted() {
    let dir = tempfile::tempdir().unwrap();
    // As if someone had written the file: a full peer and this device itself.
    let text = r#"{"v":1,"peers":[{"deviceId":"OWN-0004","waitFor":["gone"]},
        {"deviceId":"ME-0001","waitFor":["gone"]}]}"#;
    std::fs::create_dir_all(dir.path().join("friends")).unwrap();
    std::fs::write(forget_store::path(dir.path()), text).unwrap();
    let rig = Rig::with(Options {
        state_dir: Some(dir.path().to_path_buf()),
        ..Options::default()
    });
    rig.service.start();
    settle().await;
    assert_eq!(role_of(&rig, &rig.own).await, Some(Role::full()));
    assert_eq!(rig.spy.removal_calls(), 2);
    assert!(stored(dir.path()).is_empty());
}

#[tokio::test(start_paused = true)]
async fn without_a_state_dir_records_stay_in_memory_and_are_logged() {
    let mut rig = failed(None).await;
    let lines = rig.log_lines();
    let noted = lines.iter().filter(|l| l.contains("no data directory"));
    assert_eq!(noted.count(), 1);
    *rig.spy.remove_error.lock().unwrap() = None;
    rig.restart().await;
    advance(3600).await;
    assert_eq!(role_of(&rig, &rig.friend).await, Some(Role::restricted()));
    assert_eq!(rig.spy.removal_calls(), 1);
}
