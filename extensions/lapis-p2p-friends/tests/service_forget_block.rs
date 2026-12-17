//! `friend.forgetPeer` with `cause: block` (also no cause): the queued messages are cancelled
//! and the peer is removed at once. `removal_calls` is (role snapshots read, removals tried).

mod support;

use lapis_p2p_friends::channel::{AppChannel, ChannelError, RemoveError, Role};
use lapis_p2p_friends::contract::forget::{Cause, ForgetPeerParams, ForgetPeerResult};
use lapis_p2p_friends::error::ErrorCode;
use lapis_p2p_friends::fake::FakeNode;
use serde_json::json;
use support::rig::*;
use support::*;

const REMOVED: ForgetPeerResult = ForgetPeerResult {
    removed: true,
    deferred: false,
};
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

async fn queued_for(rig: &Rig, node: &FakeNode) -> Vec<String> {
    rig.me.queued_ids(node.id()).await.unwrap()
}

/// A started rig with `count` messages queued for the offline `friend`; returns their ids.
async fn with_queue(count: usize) -> (Rig, Vec<String>) {
    let rig = Rig::started().await;
    rig.net.set_online(&rig.friend, false);
    for _ in 0..count {
        rig.service
            .send(params(&[&rig.friend], b"bye", Some(3600)))
            .await
            .unwrap();
    }
    settle().await;
    let ids = queued_for(&rig, &rig.friend).await;
    assert_eq!(ids.len(), count);
    (rig, ids)
}

#[tokio::test(start_paused = true)]
async fn block_cancels_the_queued_messages_and_removes_at_once() {
    let (rig, ids) = with_queue(2).await;
    let mut params = forget(&rig.friend);
    params.cause = Cause::Block;
    assert_eq!(rig.service.forget_peer(params).await.unwrap(), REMOVED);
    assert_eq!(rig.spy.cancelled(), ids);
    assert!(queued_for(&rig, &rig.friend).await.is_empty());
    assert_eq!(role_of(&rig, &rig.friend).await, None);
    assert_eq!(rig.spy.removal_calls(), (1, 1));
}

#[tokio::test(start_paused = true)]
async fn an_absent_cause_is_block_and_never_answers_deferred() {
    let absent = |rig: &Rig| -> ForgetPeerParams {
        let text = json!({ "transport": { "kind": "p2p", "id": rig.friend.id().as_str() } });
        serde_json::from_value(text).unwrap()
    };
    let (rig, ids) = with_queue(1).await;
    assert_eq!(absent(&rig).cause, Cause::Block);
    let result = rig.service.forget_peer(absent(&rig)).await.unwrap();
    assert_eq!(result, REMOVED);
    assert_eq!(rig.spy.cancelled(), ids);

    // When the removal fails: an error, not a held back result, although messages are queued.
    let (rig, _) = with_queue(1).await;
    *rig.spy.cancel_error.lock().unwrap() = Some(ChannelError::Unavailable);
    *rig.spy.remove_error.lock().unwrap() = Some(RemoveError::Unavailable);
    let err = rig.service.forget_peer(absent(&rig)).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::Unavailable);
    assert_eq!(err.data()["retryable"], true);
}

#[tokio::test(start_paused = true)]
async fn block_of_an_already_deferred_peer_cancels_and_removes_at_once() {
    let (rig, ids) = with_queue(1).await;
    let held = rig.service.forget_peer(forget_remove(&rig.friend)).await;
    assert_eq!(held.unwrap(), HELD_BACK);
    let result = rig.service.forget_peer(forget(&rig.friend)).await.unwrap();
    assert_eq!(result, REMOVED);
    assert_eq!(rig.spy.cancelled(), ids);
    assert_eq!(role_of(&rig, &rig.friend).await, None);
}

#[tokio::test(start_paused = true)]
async fn remove_with_queued_messages_still_defers() {
    let (rig, ids) = with_queue(1).await;
    let result = rig.service.forget_peer(forget_remove(&rig.friend)).await;
    assert_eq!(result.unwrap(), HELD_BACK);
    assert!(rig.spy.cancelled().is_empty());
    assert_eq!(queued_for(&rig, &rig.friend).await, ids);
    assert_eq!(role_of(&rig, &rig.friend).await, Some(Role::restricted()));
    assert_eq!(rig.spy.removal_calls().1, 0);
}

#[tokio::test(start_paused = true)]
async fn block_of_an_own_device_cancels_nothing_and_removes_nothing() {
    let rig = Rig::started().await;
    rig.net.set_online(&rig.own, false);
    rig.service
        .send(params(&[&rig.own], b"mine", Some(3600)))
        .await
        .unwrap();
    let ids = queued_for(&rig, &rig.own).await;
    assert_eq!(ids.len(), 1);
    let result = rig.service.forget_peer(forget(&rig.own)).await.unwrap();
    assert!(!result.removed && !result.deferred);
    assert!(rig.spy.cancelled().is_empty());
    assert_eq!(queued_for(&rig, &rig.own).await, ids);
    assert_eq!(role_of(&rig, &rig.own).await, Some(Role::full()));
    assert_eq!(rig.spy.removal_calls(), (1, 0));
}

#[tokio::test(start_paused = true)]
async fn a_failed_cancel_still_removes_the_blocked_peer() {
    let (rig, ids) = with_queue(2).await;
    *rig.spy.cancel_error.lock().unwrap() = Some(ChannelError::Unavailable);
    let result = rig.service.forget_peer(forget(&rig.friend)).await.unwrap();
    assert_eq!(result, REMOVED);
    assert_eq!(rig.spy.cancelled(), ids);
    assert_eq!(role_of(&rig, &rig.friend).await, None);
    let lines = rig.log_lines();
    let said = lines
        .iter()
        .filter(|l| l.contains("could not be cancelled"));
    assert_eq!(said.count(), 1, "{lines:?}");
    assert!(lines.iter().all(|l| !l.contains("FRIEND-0002")));
}

#[tokio::test(start_paused = true)]
async fn a_failed_block_is_retried_and_cancels_again_before_each_try() {
    let (rig, ids) = with_queue(1).await;
    let id = ids[0].clone();
    *rig.spy.cancel_error.lock().unwrap() = Some(ChannelError::Unavailable);
    *rig.spy.remove_error.lock().unwrap() = Some(RemoveError::Unavailable);
    assert!(rig.service.forget_peer(forget(&rig.friend)).await.is_err());
    settle().await;
    assert_eq!(rig.spy.cancelled(), ids);
    advance(5).await;
    assert_eq!(rig.spy.cancelled(), [id.clone(), id.clone()]);
    assert_eq!(rig.spy.removal_calls().1, 2);

    *rig.spy.cancel_error.lock().unwrap() = None;
    *rig.spy.remove_error.lock().unwrap() = None;
    advance(30).await;
    assert_eq!(rig.spy.cancelled(), [id.clone(), id.clone(), id]);
    assert!(queued_for(&rig, &rig.friend).await.is_empty());
    assert_eq!(role_of(&rig, &rig.friend).await, None);
}

#[tokio::test(start_paused = true)]
async fn a_failed_block_of_a_held_back_peer_is_retried_as_a_block() {
    let (rig, ids) = with_queue(1).await;
    let held = rig.service.forget_peer(forget_remove(&rig.friend)).await;
    assert_eq!(held.unwrap(), HELD_BACK);
    // The message stays queued: a retry as a removal would hold it back again.
    *rig.spy.cancel_error.lock().unwrap() = Some(ChannelError::Unavailable);
    *rig.spy.remove_error.lock().unwrap() = Some(RemoveError::Unavailable);
    assert!(rig.service.forget_peer(forget(&rig.friend)).await.is_err());
    *rig.spy.remove_error.lock().unwrap() = None;
    advance(5).await;
    assert_eq!(rig.spy.cancelled(), [ids[0].clone(), ids[0].clone()]);
    assert_eq!(role_of(&rig, &rig.friend).await, None);
}

#[tokio::test(start_paused = true)]
async fn a_removal_asked_against_a_retrying_block_is_never_deferred() {
    let (rig, _) = with_queue(1).await;
    *rig.spy.cancel_error.lock().unwrap() = Some(ChannelError::Unavailable);
    *rig.spy.remove_error.lock().unwrap() = Some(RemoveError::Unavailable);
    assert!(rig.service.forget_peer(forget(&rig.friend)).await.is_err());
    let asked = rig.service.forget_peer(forget_remove(&rig.friend)).await;
    assert_eq!(asked.unwrap_err().code, ErrorCode::Unavailable);
    *rig.spy.remove_error.lock().unwrap() = None;
    let asked = rig.service.forget_peer(forget_remove(&rig.friend)).await;
    assert_eq!(asked.unwrap(), REMOVED);
}
