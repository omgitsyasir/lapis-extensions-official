//! A new pairing of a peer whose forget is not finished. Accepting the peer's invite removes it
//! first (the daemon refuses a device it still trusts); a running `remove` retry that learns of
//! a new pairing removes nothing, a block removes the new pairing.

mod support;

use std::path::Path;

use lapis_p2p_friends::channel::{AppChannel, ChannelError, Pairing, RemoveError, Role};
use lapis_p2p_friends::contract::forget::{ForgetPeerParams, ForgetPeerResult};
use lapis_p2p_friends::contract::pair::PairAcceptParams;
use lapis_p2p_friends::contract::topics::TOPIC_FRIENDS;
use lapis_p2p_friends::contract::wrapper::encode;
use lapis_p2p_friends::error::{ErrorCode, FriendsError};
use lapis_p2p_friends::fake::{FakeNode, RaceEdit};
use lapis_p2p_friends::service::{forget_store, MAX_CAS_ATTEMPTS};
use support::rig::*;
use support::*;
use tempfile::TempDir;

async fn role_of(rig: &Rig, node: &FakeNode) -> Option<Role> {
    let peers = rig.me.peers().await.unwrap();
    let found = peers.into_iter().find(|p| &p.device_id == node.id());
    found.map(|p| p.role)
}

fn recorded(dir: &Path) -> usize {
    forget_store::load(dir, &|line| panic!("{line}")).len()
}

async fn started() -> (Rig, TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let rig = Rig::with(Options {
        state_dir: Some(dir.path().to_path_buf()),
        ..Options::default()
    });
    rig.service.start();
    settle().await;
    (rig, dir)
}

/// A removal held back for one queued message; returns its id.
async fn held_back() -> (Rig, TempDir, String) {
    let (rig, dir) = started().await;
    rig.net.set_online(&rig.friend, false);
    let message = params(&[&rig.friend], b"bye", Some(3600));
    rig.service.send(message).await.unwrap();
    let held = ForgetPeerResult {
        removed: false,
        deferred: true,
    };
    let result = rig.service.forget_peer(forget_remove(&rig.friend)).await;
    assert_eq!(result.unwrap(), held);
    settle().await;
    let mut ids = rig.me.queued_ids(rig.friend.id()).await.unwrap();
    (rig, dir, ids.remove(0))
}

fn fail_removals(rig: &Rig, fail: bool) {
    *rig.spy.remove_error.lock().unwrap() = fail.then_some(RemoveError::Unavailable);
}

async fn accept(rig: &Rig, code: &str) -> Result<(), FriendsError> {
    let pairing = code.to_owned();
    let result = rig.service.pair_accept(PairAcceptParams { pairing }).await;
    result.map(|_| ())
}

async fn friend_invite(rig: &Rig) -> String {
    rig.friend.pair_start(600).await.unwrap()
}

#[tokio::test(start_paused = true)]
async fn accepting_an_invite_lifts_a_held_back_removal() {
    let (rig, dir, id) = held_back().await;
    let code = friend_invite(&rig).await;
    accept(&rig, &code).await.unwrap();
    assert_eq!(rig.spy.removal_calls().1, 1);
    assert_eq!(role_of(&rig, &rig.friend).await, Some(Role::restricted()));
    assert_eq!(recorded(dir.path()), 0);
    // A removal held back for delivery cancels nothing.
    assert!(rig.spy.cancelled().is_empty());
    assert_eq!(rig.me.queued_ids(rig.friend.id()).await.unwrap(), [id]);
    advance(3600).await;
    assert_eq!(role_of(&rig, &rig.friend).await, Some(Role::restricted()));
}

#[tokio::test(start_paused = true)]
async fn accepting_an_invite_during_a_retrying_block_cancels_removes_and_pairs() {
    let (rig, dir, id) = held_back().await;
    *rig.spy.cancel_error.lock().unwrap() = Some(ChannelError::Unavailable);
    fail_removals(&rig, true);
    assert!(rig.service.forget_peer(forget(&rig.friend)).await.is_err());
    *rig.spy.cancel_error.lock().unwrap() = None;
    fail_removals(&rig, false);
    let code = friend_invite(&rig).await;
    accept(&rig, &code).await.unwrap();
    assert_eq!(rig.spy.cancelled(), [id.clone(), id]);
    assert!(rig.me.queued_ids(rig.friend.id()).await.unwrap().is_empty());
    assert_eq!(rig.spy.removal_calls().1, 2);
    assert_eq!(role_of(&rig, &rig.friend).await, Some(Role::restricted()));
    assert_eq!(recorded(dir.path()), 0);
}

#[tokio::test(start_paused = true)]
async fn a_removal_that_cannot_be_made_keeps_the_record_and_the_invite() {
    let (rig, dir, _) = held_back().await;
    let code = friend_invite(&rig).await;
    let unavailable = |err: FriendsError| {
        assert_eq!(err.code, ErrorCode::Unavailable);
        assert_eq!(err.data()["retryable"], true);
    };
    fail_removals(&rig, true);
    unavailable(accept(&rig, &code).await.unwrap_err());
    fail_removals(&rig, false);
    *rig.spy.snapshot_error.lock().unwrap() = Some(RemoveError::Unavailable);
    unavailable(accept(&rig, &code).await.unwrap_err());
    *rig.spy.snapshot_error.lock().unwrap() = None;
    for n in 0..MAX_CAS_ATTEMPTS {
        let other = RaceEdit::AddPeer(pid(&format!("OTHER-000{n}")));
        rig.net.race_next_remove(&rig.me, &rig.friend, other);
    }
    unavailable(accept(&rig, &code).await.unwrap_err());
    assert_eq!(recorded(dir.path()), 1);
    assert_eq!(role_of(&rig, &rig.friend).await, Some(Role::restricted()));
    accept(&rig, &code).await.unwrap();
    assert_eq!(recorded(dir.path()), 0);
}

#[tokio::test(start_paused = true)]
async fn accepting_an_invite_never_removes_a_pending_peer_that_is_full_or_admin() {
    for role in [Role::full(), Role::admin()] {
        let (rig, dir, _) = held_back().await;
        rig.net.set_role(&rig.me, &rig.friend, role.clone());
        let code = friend_invite(&rig).await;
        // Still trusted, so the daemon refuses the pairing.
        let err = accept(&rig, &code).await.unwrap_err();
        assert_eq!(err.code, ErrorCode::PairFailed);
        assert_eq!(rig.spy.removal_calls().1, 0);
        assert_eq!(role_of(&rig, &rig.friend).await, Some(role));
        assert_eq!(recorded(dir.path()), 0);
    }
}

#[tokio::test(start_paused = true)]
async fn a_pairing_without_a_device_id_leaves_the_record_alone() {
    let (rig, dir, _) = held_back().await;
    let codes = [
        "ABCD-EFGH",
        "lapis://pair?v=1&k=x",
        "lapis://pair?v=1&id=%%",
    ];
    for code in codes {
        let err = accept(&rig, code).await.unwrap_err();
        assert_eq!(err.code, ErrorCode::PairRejected, "{code}");
    }
    assert_eq!(rig.spy.removal_calls().1, 0);
    assert_eq!(recorded(dir.path()), 1);
}

/// The friend removed this device and accepts its invite: only the daemon's event says so.
async fn friend_accepts_my_invite(rig: &Rig) {
    rig.net.remove_peer(&rig.friend, &rig.me);
    let code = rig.me.pair_start(600).await.unwrap();
    rig.friend.pair_accept(&code).await.unwrap();
}

/// A forget whose removal failed once; the next removal can work.
async fn retrying(asked: fn(&FakeNode) -> ForgetPeerParams) -> (Rig, TempDir) {
    let (rig, dir) = started().await;
    fail_removals(&rig, true);
    assert!(rig.service.forget_peer(asked(&rig.friend)).await.is_err());
    fail_removals(&rig, false);
    settle().await;
    (rig, dir)
}

#[tokio::test(start_paused = true)]
async fn a_retry_at_its_removal_stops_when_the_peer_is_paired_again() {
    let (rig, dir) = retrying(forget_remove).await;
    let release = rig.spy.hold_removes();
    advance(5).await;
    assert_eq!(rig.spy.removal_calls().1, 2);
    // The config version moves on: the removal is stale and the role is read again.
    friend_accepts_my_invite(&rig).await;
    release.send(()).unwrap();
    settle().await;
    assert_eq!(rig.spy.removal_calls().1, 2);
    assert_eq!(role_of(&rig, &rig.friend).await, Some(Role::restricted()));
    assert_eq!(recorded(dir.path()), 0);
}

#[tokio::test(start_paused = true)]
async fn a_retry_at_its_role_read_stops_when_the_peer_is_paired_again() {
    let (mut rig, dir) = retrying(forget_remove).await;
    rig.net.pair(&rig.me, &rig.friend2);
    let _inbox = rig.listen(&rig.friend2).await;
    let release = rig.spy.hold_snapshots();
    advance(5).await;
    friend_accepts_my_invite(&rig).await;
    // Another event that arrived meanwhile is still handled afterwards.
    rig.friend2
        .send(rig.me.id(), TOPIC_FRIENDS, encode(b"hello"), now())
        .await
        .unwrap();
    rig.drain();
    release.send(()).unwrap();
    settle().await;
    assert_eq!(rig.spy.removal_calls().1, 1);
    assert_eq!(role_of(&rig, &rig.friend).await, Some(Role::restricted()));
    assert_eq!(recorded(dir.path()), 0);
    assert_eq!(Rig::received(&rig.drain()).len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_block_record_survives_a_paired_event_and_removes_the_new_pairing() {
    let (rig, dir) = retrying(forget).await;
    friend_accepts_my_invite(&rig).await;
    settle().await;
    assert_eq!(recorded(dir.path()), 1);
    assert_eq!(role_of(&rig, &rig.friend).await, Some(Role::restricted()));
    advance(5).await;
    assert_eq!(role_of(&rig, &rig.friend).await, None);
    assert_eq!(recorded(dir.path()), 0);
}

#[tokio::test(start_paused = true)]
async fn a_running_block_retry_is_not_stopped_by_a_paired_event() {
    let (rig, dir) = retrying(forget).await;
    let release = rig.spy.hold_removes();
    advance(5).await;
    friend_accepts_my_invite(&rig).await;
    release.send(()).unwrap();
    settle().await;
    assert_eq!(role_of(&rig, &rig.friend).await, None);
    assert_eq!(recorded(dir.path()), 0);
}
