//! `friend.forgetPeer`: only a `restricted` peer is ever removed.

mod support;

use lapis_p2p_friends::channel::{AppChannel, Pairing, Role};
use lapis_p2p_friends::contract::forget::{ForgetPeerParams, ForgetPeerResult};
use lapis_p2p_friends::contract::pair::PairAcceptParams;
use lapis_p2p_friends::contract::TransportId;
use lapis_p2p_friends::error::ErrorCode;
use lapis_p2p_friends::fake::FakeNode;
use support::rig::*;
use support::*;

const NOT_REMOVED: ForgetPeerResult = ForgetPeerResult { removed: false };

/// The role `me` grants `node`, read from the daemon.
async fn role_of(rig: &Rig, node: &FakeNode) -> Option<Role> {
    let peers = rig.me.peers().await.unwrap();
    peers
        .into_iter()
        .find(|p| &p.device_id == node.id())
        .map(|p| p.role)
}

fn named(kind: &str, id: &str) -> ForgetPeerParams {
    ForgetPeerParams {
        transport: TransportId {
            kind: kind.into(),
            id: id.into(),
        },
        cause: Default::default(),
    }
}

/// `own` is paired with `role`; forgetting it removes nothing.
async fn never_removes(role: Role) {
    let rig = Rig::started().await;
    rig.net.set_role(&rig.me, &rig.own, role.clone());
    let result = rig.service.forget_peer(forget(&rig.own)).await.unwrap();
    assert_eq!(result, NOT_REMOVED);
    assert_eq!(role_of(&rig, &rig.own).await, Some(role));
    assert_eq!(rig.spy.removal_calls(), 1);
}

#[tokio::test(start_paused = true)]
async fn forget_removes_a_restricted_peer_and_answers_removed_true() {
    let rig = Rig::started().await;
    let result = rig.service.forget_peer(forget(&rig.friend)).await.unwrap();
    assert!(result.removed);
    assert_eq!(role_of(&rig, &rig.friend).await, None);
    assert_eq!(role_of(&rig, &rig.own).await, Some(Role::full()));
    assert_eq!(rig.spy.removal_calls(), 1);
    // The removal is local: the other side still trusts this device.
    let theirs = rig.friend.peers().await.unwrap();
    assert!(theirs.iter().any(|p| &p.device_id == rig.me.id()));
}

#[tokio::test(start_paused = true)]
async fn forget_never_removes_a_full_peer() {
    never_removes(Role::full()).await;
}

#[tokio::test(start_paused = true)]
async fn forget_never_removes_an_admin_peer() {
    never_removes(Role::admin()).await;
}

#[tokio::test(start_paused = true)]
async fn forget_never_removes_a_peer_with_an_unknown_role() {
    for name in ["something-else", "Restricted", "restricted ", ""] {
        never_removes(Role::new(name)).await;
    }
}

#[tokio::test(start_paused = true)]
async fn forget_of_an_unpaired_device_answers_removed_false() {
    let rig = Rig::started().await;
    let result = rig.service.forget_peer(forget(&rig.friend2)).await.unwrap();
    assert_eq!(result, NOT_REMOVED);
    assert_eq!(rig.spy.removal_calls(), 1);
}

#[tokio::test(start_paused = true)]
async fn forget_of_this_devices_own_id_answers_removed_false() {
    let rig = Rig::started().await;
    let result = rig.service.forget_peer(forget(&rig.me)).await.unwrap();
    assert_eq!(result, NOT_REMOVED);
}

#[tokio::test(start_paused = true)]
async fn forget_of_a_foreign_transport_kind_answers_removed_false() {
    let rig = Rig::started().await;
    for params in [
        named("matrix", "FRIEND-0002"),
        named("p2p", "not a device id"),
    ] {
        let result = rig.service.forget_peer(params).await.unwrap();
        assert_eq!(result, NOT_REMOVED);
    }
    assert_eq!(rig.spy.removal_calls(), 0);
    assert_eq!(role_of(&rig, &rig.friend).await, Some(Role::restricted()));
}

#[tokio::test(start_paused = true)]
async fn forget_with_a_malformed_transport_is_a_bad_request() {
    let rig = Rig::started().await;
    for params in [
        named("P2P", "FRIEND-0002"),
        named("p2p", ""),
        named("p2p", &"A".repeat(129)),
    ] {
        let err = rig.service.forget_peer(params).await.unwrap_err();
        assert_eq!(err.code, ErrorCode::BadRequest);
    }
    assert_eq!(rig.spy.removal_calls(), 0);
}

#[tokio::test(start_paused = true)]
async fn forget_works_without_app_messages() {
    let rig = Rig::new();
    rig.net.set_app_messages(&rig.me, false);
    rig.service.start();
    settle().await;
    let result = rig.service.forget_peer(forget(&rig.friend)).await.unwrap();
    assert!(result.removed);
    assert_eq!(role_of(&rig, &rig.friend).await, None);
}

#[tokio::test(start_paused = true)]
async fn forget_with_the_daemon_down_is_unavailable_and_retryable() {
    let rig = Rig::started().await;
    rig.net.drop_connection(&rig.me);
    let err = rig
        .service
        .forget_peer(forget(&rig.friend))
        .await
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::Unavailable);
    assert_eq!(err.data()["retryable"], true);
    // The session sees the loss and waits for its backoff.
    settle().await;
    rig.net.restore_connection(&rig.me);
    assert_eq!(role_of(&rig, &rig.friend).await, Some(Role::restricted()));
    // The next session makes the removal.
    advance(2).await;
    assert_eq!(role_of(&rig, &rig.friend).await, None);
}

#[tokio::test(start_paused = true)]
async fn a_daemon_without_conditional_removal_removes_nothing_and_answers_retryable_unavailable() {
    let rig = Rig::started().await;
    rig.net.set_conditional_remove(&rig.me, false);
    let err = rig
        .service
        .forget_peer(forget(&rig.friend))
        .await
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::Unavailable);
    assert_eq!(err.data()["retryable"], true);
    assert_eq!(rig.spy.removal_calls(), 1);
    assert_eq!(role_of(&rig, &rig.friend).await, Some(Role::restricted()));
    let lines = rig.log_lines();
    assert!(lines.iter().any(|l| l.contains("lapis-p2p v0.2.0")));
    assert!(lines.iter().all(|l| !l.contains("FRIEND-0002")));
}

#[tokio::test(start_paused = true)]
async fn a_forgotten_peer_leaves_the_peer_seen_scope() {
    let mut rig = Rig::started().await;
    let _inbox = rig.listen(&rig.friend).await;
    rig.service
        .send(params(&[&rig.friend], b"hi", None))
        .await
        .unwrap();
    settle().await;
    let seen = Rig::seen(&rig.drain());
    assert!(seen.iter().any(|(id, ..)| id == "FRIEND-0002"));

    let result = rig.service.forget_peer(forget(&rig.friend)).await.unwrap();
    assert!(result.removed);
    settle().await;
    // Paired again by someone else while offline: it is not a contact of core's any more.
    rig.net.set_online(&rig.friend, false);
    settle().await;
    rig.net.pair(&rig.me, &rig.friend);
    settle().await;
    let seen = Rig::seen(&rig.drain());
    let friend: Vec<bool> = seen
        .iter()
        .filter(|(id, ..)| id == "FRIEND-0002")
        .map(|s| s.1)
        .collect();
    assert_eq!(friend, [false], "{seen:?}");
}

#[tokio::test(start_paused = true)]
async fn forget_waits_for_a_pair_accept_in_flight_and_then_sees_its_peer() {
    let rig = Rig::started().await;
    let code = rig.friend2.pair_start(600).await.unwrap();
    // The accept pairs, then stops while it reads the new peer's state.
    let release = rig.spy.hold_peers();
    let service = rig.service.clone();
    let accept = tokio::spawn(async move {
        service
            .pair_accept(PairAcceptParams { pairing: code })
            .await
    });
    settle().await;
    let service = rig.service.clone();
    let params = forget(&rig.friend2);
    let forgetting = tokio::spawn(async move { service.forget_peer(params).await });
    settle().await;
    assert!(!accept.is_finished() && !forgetting.is_finished());
    assert_eq!(rig.spy.removal_calls(), 0);

    release.send(()).unwrap();
    accept.await.unwrap().unwrap();
    assert!(forgetting.await.unwrap().unwrap().removed);
    let peers = rig.me.peers().await.unwrap();
    assert!(peers.iter().all(|p| &p.device_id != rig.friend2.id()));
}

#[tokio::test(start_paused = true)]
async fn concurrent_forgets_of_one_peer_remove_it_once() {
    let rig = Rig::started().await;
    let (one, two) = tokio::join!(
        rig.service.forget_peer(forget(&rig.friend)),
        rig.service.forget_peer(forget(&rig.friend)),
    );
    let removed = [one.unwrap().removed, two.unwrap().removed];
    assert_eq!(removed.iter().filter(|r| **r).count(), 1);
    // The second one tries only after the first is done, and finds nobody.
    assert_eq!(rig.spy.removal_calls(), 2);
    assert_eq!(role_of(&rig, &rig.friend).await, None);
}

#[tokio::test(start_paused = true)]
async fn a_role_raised_while_the_removal_is_on_its_way_is_not_removed() {
    let rig = Rig::started().await;
    let release = rig.spy.hold_removes();
    let service = rig.service.clone();
    let params = forget(&rig.friend);
    let forgetting = tokio::spawn(async move { service.forget_peer(params).await });
    settle().await;
    rig.net.set_role(&rig.me, &rig.friend, Role::full());
    release.send(()).unwrap();
    assert_eq!(forgetting.await.unwrap().unwrap(), NOT_REMOVED);
    assert_eq!(role_of(&rig, &rig.friend).await, Some(Role::full()));
}

#[tokio::test(start_paused = true)]
async fn a_removal_drops_what_was_queued_for_the_peer() {
    let rig = Rig::started().await;
    rig.net.set_online(&rig.friend, false);
    let message = params(&[&rig.friend], b"bye", Some(3600));
    rig.service.send(message).await.unwrap();
    assert_eq!(rig.me.pending().unwrap().len(), 1);
    let result = rig.service.forget_peer(forget_remove(&rig.friend)).await;
    assert!(result.unwrap().removed);
    assert!(rig.me.pending().unwrap().is_empty());
}
