//! `friend.forgetPeer` while messages are still queued for the peer: the removal is held back
//! until they are gone. `removal_calls` is (role snapshots read, removals tried).

mod support;

use lapis_p2p_friends::channel::{AppChannel, Pairing, Role};
use lapis_p2p_friends::contract::forget::ForgetPeerResult;
use lapis_p2p_friends::contract::mapping::TransportState;
use lapis_p2p_friends::contract::pair::PairAcceptParams;
use lapis_p2p_friends::contract::topics::TOPIC_FRIENDS;
use lapis_p2p_friends::fake::FakeNode;
use support::rig::*;
use support::*;

const HELD_BACK: ForgetPeerResult = ForgetPeerResult {
    removed: false,
    deferred: true,
};
const REMOVED: ForgetPeerResult = ForgetPeerResult {
    removed: true,
    deferred: false,
};

/// The role `me` grants `node`, read from the daemon.
async fn role_of(rig: &Rig, node: &FakeNode) -> Option<Role> {
    let peers = rig.me.peers().await.unwrap();
    peers
        .into_iter()
        .find(|p| &p.device_id == node.id())
        .map(|p| p.role)
}

/// Queues a message of `ttl` seconds for the offline `node`; returns its id.
async fn queue_for(rig: &Rig, node: &FakeNode, ttl: u64) -> String {
    rig.net.set_online(node, false);
    let before = rig.me.queued_ids(node.id()).await.unwrap();
    let sent = rig
        .service
        .send(params(&[node], b"bye", Some(ttl)))
        .await
        .unwrap();
    assert_eq!(sent.results[0].state, TransportState::Queued);
    let after = rig.me.queued_ids(node.id()).await.unwrap();
    after.into_iter().find(|id| !before.contains(id)).unwrap()
}

async fn forget_of(rig: &Rig, node: &FakeNode) -> ForgetPeerResult {
    rig.service.forget_peer(forget_remove(node)).await.unwrap()
}

/// A started rig whose friend has one queued message of `ttl` seconds and was then forgotten.
async fn held_back(ttl: u64) -> (Rig, String) {
    let rig = Rig::started().await;
    let id = queue_for(&rig, &rig.friend, ttl).await;
    assert_eq!(forget_of(&rig, &rig.friend).await, HELD_BACK);
    settle().await;
    (rig, id)
}

#[tokio::test(start_paused = true)]
async fn a_restricted_peer_with_queued_messages_is_deferred_not_removed() {
    let (rig, id) = held_back(3600).await;
    assert_eq!(role_of(&rig, &rig.friend).await, Some(Role::restricted()));
    assert_eq!(rig.spy.removal_calls().1, 0);
    assert_eq!(rig.me.queued_ids(rig.friend.id()).await.unwrap(), [id]);
}

#[tokio::test(start_paused = true)]
async fn the_deferred_peer_is_removed_once_its_queue_is_delivered() {
    let (rig, _) = held_back(3600).await;
    let mut inbox = rig.listen(&rig.friend).await;
    rig.net.set_online(&rig.friend, true);
    settle().await;
    assert_eq!(messages(&drain(&mut inbox)).len(), 1);
    assert_eq!(role_of(&rig, &rig.friend).await, None);
    assert_eq!(rig.spy.removal_calls().1, 1);
}

#[tokio::test(start_paused = true)]
async fn the_deferred_peer_is_removed_once_its_queued_message_expires() {
    let (rig, _) = held_back(90).await;
    // The first recheck finds the message still queued.
    advance(61).await;
    assert_eq!(role_of(&rig, &rig.friend).await, Some(Role::restricted()));
    // It expires before the next recheck.
    advance(30).await;
    assert_eq!(role_of(&rig, &rig.friend).await, None);
}

#[tokio::test(start_paused = true)]
async fn a_message_queued_after_forget_does_not_extend_the_deferral() {
    let (rig, _) = held_back(90).await;
    // `friend.send` refuses a pending peer: queued at the daemon, as a send in flight would be.
    let later = rig
        .me
        .send(
            rig.friend.id(),
            TOPIC_FRIENDS,
            payload("late"),
            queued(Some(10_000)),
        )
        .await
        .unwrap()
        .id;
    assert_eq!(forget_of(&rig, &rig.friend).await, HELD_BACK);
    advance(91).await;
    assert_eq!(role_of(&rig, &rig.friend).await, None);
    assert_eq!(rig.me.queued_ids(rig.friend.id()).await.unwrap(), [later]);
}

#[tokio::test(start_paused = true)]
async fn a_deferred_peer_raised_to_full_is_never_removed_and_its_record_goes() {
    let (rig, id) = held_back(3600).await;
    rig.net.set_role(&rig.me, &rig.friend, Role::full());
    advance(61).await;
    assert_eq!(role_of(&rig, &rig.friend).await, Some(Role::full()));
    // Lowered again, with the queue gone: the old request is not revived.
    rig.net.set_role(&rig.me, &rig.friend, Role::restricted());
    rig.me.cancel(&id).unwrap();
    advance(130).await;
    assert_eq!(role_of(&rig, &rig.friend).await, Some(Role::restricted()));
    assert_eq!(rig.spy.removal_calls().1, 0);
}

#[tokio::test(start_paused = true)]
async fn a_deferred_peer_paired_again_cancels_the_deferral() {
    // This device accepts the friend's invite.
    let (rig, id) = held_back(3600).await;
    let code = rig.friend.pair_start(600).await.unwrap();
    rig.service
        .pair_accept(PairAcceptParams { pairing: code })
        .await
        .unwrap();
    rig.me.cancel(&id).unwrap();
    advance(130).await;
    assert_eq!(role_of(&rig, &rig.friend).await, Some(Role::restricted()));

    // The friend removed this device and accepts its invite: only the daemon's event says so.
    rig.net.remove_peer(&rig.friend, &rig.me);
    let id = queue_for(&rig, &rig.friend, 3600).await;
    assert_eq!(forget_of(&rig, &rig.friend).await, HELD_BACK);
    let code = rig.me.pair_start(600).await.unwrap();
    rig.friend.pair_accept(&code).await.unwrap();
    settle().await;
    rig.me.cancel(&id).unwrap();
    advance(130).await;
    assert_eq!(role_of(&rig, &rig.friend).await, Some(Role::restricted()));
    // Only the removal made before pairing in the first half.
    assert_eq!(rig.spy.removal_calls().1, 1);
}

#[tokio::test(start_paused = true)]
async fn a_cancelled_message_is_noticed_by_the_60_second_recheck() {
    let (rig, id) = held_back(3600).await;
    // A cancel sends no event.
    rig.me.cancel(&id).unwrap();
    advance(59).await;
    assert_eq!(role_of(&rig, &rig.friend).await, Some(Role::restricted()));
    advance(2).await;
    assert_eq!(role_of(&rig, &rig.friend).await, None);
}

#[tokio::test(start_paused = true)]
async fn forget_again_of_a_deferred_peer_is_idempotent() {
    let (rig, id) = held_back(3600).await;
    assert_eq!(forget_of(&rig, &rig.friend).await, HELD_BACK);
    assert_eq!(forget_of(&rig, &rig.friend).await, HELD_BACK);
    assert_eq!(rig.spy.removal_calls().1, 0);
    // With the queue gone, asking again removes without waiting for the recheck.
    rig.me.cancel(&id).unwrap();
    assert_eq!(forget_of(&rig, &rig.friend).await, REMOVED);
    let again = forget_of(&rig, &rig.friend).await;
    assert!(!again.removed && !again.deferred);
    assert_eq!(rig.spy.removal_calls().1, 1);
}

#[tokio::test(start_paused = true)]
async fn over_the_deferral_cap_the_peer_is_removed_at_once() {
    let rig = Rig::with(Options {
        max_deferred: 1,
        ..Options::default()
    });
    rig.net.pair(&rig.me, &rig.friend2);
    rig.service.start();
    settle().await;
    queue_for(&rig, &rig.friend, 3600).await;
    queue_for(&rig, &rig.friend2, 3600).await;
    assert_eq!(forget_of(&rig, &rig.friend).await, HELD_BACK);
    assert_eq!(forget_of(&rig, &rig.friend2).await, REMOVED);
    assert_eq!(role_of(&rig, &rig.friend2).await, None);
    assert_eq!(role_of(&rig, &rig.friend).await, Some(Role::restricted()));
}

#[tokio::test(start_paused = true)]
async fn without_app_messages_forget_removes_at_once() {
    let rig = Rig::started().await;
    queue_for(&rig, &rig.friend, 3600).await;
    rig.net.set_app_messages(&rig.me, false);
    assert_eq!(forget_of(&rig, &rig.friend).await, REMOVED);
    assert_eq!(role_of(&rig, &rig.friend).await, None);
}
