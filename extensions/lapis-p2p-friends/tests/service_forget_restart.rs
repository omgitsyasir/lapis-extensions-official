//! Held back forgets over a restart of the sidecar. A restart never removes a peer by another
//! way than the role check.

mod support;

use std::path::Path;

use lapis_p2p_friends::channel::{AppChannel, Role};
use lapis_p2p_friends::contract::forget::ForgetPeerResult;
use lapis_p2p_friends::fake::FakeNode;
use lapis_p2p_friends::service::forget_store;
use support::rig::*;
use support::*;

const HELD_BACK: ForgetPeerResult = ForgetPeerResult {
    removed: false,
    deferred: true,
};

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

/// A started rig whose offline friend has a queued message and was then forgotten.
async fn held_back(state_dir: Option<&Path>) -> Rig {
    let rig = Rig::with(Options {
        state_dir: state_dir.map(Path::to_path_buf),
        ..Options::default()
    });
    rig.service.start();
    settle().await;
    rig.net.set_online(&rig.friend, false);
    rig.service
        .send(params(&[&rig.friend], b"bye", Some(3600)))
        .await
        .unwrap();
    let result = rig
        .service
        .forget_peer(forget_remove(&rig.friend))
        .await
        .unwrap();
    assert_eq!(result, HELD_BACK);
    settle().await;
    rig
}

async fn cancel_queued(rig: &Rig) {
    for id in rig.me.queued_ids(rig.friend.id()).await.unwrap() {
        rig.me.cancel(&id).unwrap();
    }
}

#[tokio::test(start_paused = true)]
async fn a_deferred_forget_survives_a_sidecar_restart() {
    let dir = tempfile::tempdir().unwrap();
    let mut rig = held_back(Some(dir.path())).await;
    assert_eq!(stored(dir.path()), ["FRIEND-0002"]);
    rig.restart().await;
    // Still queued: still held back.
    assert_eq!(role_of(&rig, &rig.friend).await, Some(Role::restricted()));
    let _inbox = rig.listen(&rig.friend).await;
    rig.net.set_online(&rig.friend, true);
    settle().await;
    assert_eq!(role_of(&rig, &rig.friend).await, None);
    assert!(stored(dir.path()).is_empty());

    // A queue that emptied while the sidecar was down is noticed when its session starts.
    let dir = tempfile::tempdir().unwrap();
    let mut rig = held_back(Some(dir.path())).await;
    rig.service.stop().await;
    cancel_queued(&rig).await;
    rig.restart().await;
    assert_eq!(role_of(&rig, &rig.friend).await, None);
    assert!(stored(dir.path()).is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_deferred_peer_removed_by_someone_else_while_stopped_drops_its_record() {
    let dir = tempfile::tempdir().unwrap();
    let mut rig = held_back(Some(dir.path())).await;
    rig.service.stop().await;
    rig.net.remove_peer(&rig.me, &rig.friend);
    rig.restart().await;
    assert!(stored(dir.path()).is_empty());
    assert_eq!(rig.spy.removal_calls().1, 0);
}

#[tokio::test(start_paused = true)]
async fn a_stored_record_never_removes_a_peer_that_is_not_restricted() {
    let dir = tempfile::tempdir().unwrap();
    // As if someone had written the file: an own device and this device itself.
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
    assert_eq!(rig.spy.removal_calls().1, 0);
    assert!(stored(dir.path()).is_empty());
}

#[tokio::test(start_paused = true)]
async fn without_a_state_dir_deferrals_stay_in_memory_and_are_logged() {
    let mut rig = held_back(None).await;
    let noted = |rig: &Rig| {
        let lines = rig.log_lines();
        lines
            .iter()
            .filter(|l| l.contains("no data directory"))
            .count()
    };
    assert_eq!(noted(&rig), 1);
    rig.restart().await;
    cancel_queued(&rig).await;
    advance(130).await;
    assert_eq!(role_of(&rig, &rig.friend).await, Some(Role::restricted()));
    assert_eq!(rig.spy.removal_calls().1, 0);
}
