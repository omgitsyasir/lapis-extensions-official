//! A new pairing of a peer whose forget is not finished. Accepting the peer's invite removes it
//! first (the daemon refuses a device it still trusts); a pairing that only the daemon's event
//! reports ends no record, and the retry removes it.

mod support;

use std::path::Path;

use lapis_p2p_friends::channel::{AppChannel, Pairing, RemoveError, Role};
use lapis_p2p_friends::contract::forget::ForgetPeerParams;
use lapis_p2p_friends::contract::pair::PairAcceptParams;
use lapis_p2p_friends::error::{ErrorCode, FriendsError};
use lapis_p2p_friends::fake::FakeNode;
use lapis_p2p_friends::service::forget_store;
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
async fn accepting_an_invite_of_a_pending_peer_removes_it_first_and_pairs() {
    let (rig, dir) = retrying(forget).await;
    let code = friend_invite(&rig).await;
    accept(&rig, &code).await.unwrap();
    assert_eq!(rig.spy.removal_calls(), 2);
    assert_eq!(recorded(dir.path()), 0);
    advance(3600).await;
    assert_eq!(role_of(&rig, &rig.friend).await, Some(Role::restricted()));
}

/// The request is dropped before it ever runs; the accept keeps the record it made.
#[tokio::test(start_paused = true)]
async fn a_forget_read_while_pair_accept_removes_the_old_pairing_keeps_its_record() {
    let (rig, dir) = retrying(forget).await;
    let release = rig.spy.hold_removes();
    let pairing = friend_invite(&rig).await;
    let service = rig.service.clone();
    let accepting =
        tokio::spawn(async move { service.pair_accept(PairAcceptParams { pairing }).await });
    settle().await;
    drop(rig.service.forget_peer(forget(&rig.friend)));
    release.send(()).unwrap();
    accepting.await.unwrap().unwrap();
    assert_eq!(recorded(dir.path()), 1);
    assert_eq!(role_of(&rig, &rig.friend).await, Some(Role::restricted()));
    advance(5).await;
    assert_eq!(role_of(&rig, &rig.friend).await, None);
    assert_eq!(recorded(dir.path()), 0);
}

#[tokio::test(start_paused = true)]
async fn a_removal_that_cannot_be_made_keeps_the_record_and_the_invite() {
    let (rig, dir) = retrying(forget).await;
    let code = friend_invite(&rig).await;
    for error in [RemoveError::Unavailable, RemoveError::Unsupported] {
        *rig.spy.remove_error.lock().unwrap() = Some(error);
        let err = accept(&rig, &code).await.unwrap_err();
        assert_eq!(err.code, ErrorCode::Unavailable);
        assert_eq!(err.data()["retryable"], true);
    }
    assert_eq!(recorded(dir.path()), 1);
    assert_eq!(role_of(&rig, &rig.friend).await, Some(Role::restricted()));
    fail_removals(&rig, false);
    accept(&rig, &code).await.unwrap();
    assert_eq!(recorded(dir.path()), 0);
}

#[tokio::test(start_paused = true)]
async fn accepting_an_invite_never_removes_a_pending_peer_that_is_full_or_admin() {
    for role in [Role::full(), Role::admin()] {
        let (rig, dir) = retrying(forget).await;
        rig.net.set_role(&rig.me, &rig.friend, role.clone());
        let code = friend_invite(&rig).await;
        // Still trusted, so the daemon refuses the pairing.
        let err = accept(&rig, &code).await.unwrap_err();
        assert_eq!(err.code, ErrorCode::PairFailed);
        // The failed forget, then the one tried before pairing.
        assert_eq!(rig.spy.removal_calls(), 2);
        assert_eq!(role_of(&rig, &rig.friend).await, Some(role));
        assert_eq!(recorded(dir.path()), 0);
    }
}

#[tokio::test(start_paused = true)]
async fn a_pairing_without_a_device_id_leaves_the_record_alone() {
    let (rig, dir) = retrying(forget).await;
    let codes = [
        "ABCD-EFGH",
        "lapis://pair?v=1&k=x",
        "lapis://pair?v=1&id=%%",
    ];
    for code in codes {
        let err = accept(&rig, code).await.unwrap_err();
        assert_eq!(err.code, ErrorCode::PairRejected, "{code}");
    }
    assert_eq!(rig.spy.removal_calls(), 1);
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
async fn a_paired_event_never_ends_a_record_and_the_retry_removes_the_new_pairing() {
    for asked in [forget, forget_remove] {
        let (rig, dir) = retrying(asked).await;
        friend_accepts_my_invite(&rig).await;
        settle().await;
        assert_eq!(recorded(dir.path()), 1);
        assert_eq!(role_of(&rig, &rig.friend).await, Some(Role::restricted()));
        advance(5).await;
        assert_eq!(role_of(&rig, &rig.friend).await, None);
        assert_eq!(recorded(dir.path()), 0);
    }
}
