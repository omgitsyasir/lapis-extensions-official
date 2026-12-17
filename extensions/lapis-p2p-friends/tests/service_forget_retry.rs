//! A forget that could not be finished keeps a record and is retried until the peer is removed
//! or there is nothing to remove. `removal_calls` counts the removals tried.

mod support;

use lapis_p2p_friends::channel::{AppChannel, RemoveError, Role};
use lapis_p2p_friends::error::ErrorCode;
use lapis_p2p_friends::fake::FakeNode;
use lapis_p2p_friends::service::forget_store::{self, Records};
use lapis_p2p_friends::service::RETRY_BACKOFF_SECONDS;
use support::rig::*;
use support::*;
use tempfile::TempDir;

async fn role_of(rig: &Rig, node: &FakeNode) -> Option<Role> {
    let peers = rig.me.peers().await.unwrap();
    peers
        .into_iter()
        .find(|p| &p.device_id == node.id())
        .map(|p| p.role)
}

fn stored(dir: &TempDir) -> Records {
    forget_store::load(dir.path(), &|line| panic!("{line}"))
}

/// The one record on disk: the friend's removal, due.
fn friend_is_due(rig: &Rig, dir: &TempDir) {
    let want = Records::from([rig.friend.id().clone()]);
    assert_eq!(stored(dir), want);
}

fn daemon_error() -> Option<RemoveError> {
    Some(RemoveError::Failed {
        code: -32000,
        message: "Alice's Desktop refused".into(),
    })
}

/// A started rig with a data directory.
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

/// The request is answered with the retryable error, not with a result.
async fn forget_fails(rig: &Rig) {
    let err = rig
        .service
        .forget_peer(forget_remove(&rig.friend))
        .await
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::Unavailable);
    assert_eq!(err.data()["retryable"], true);
    assert!(!err.message.contains("Alice"), "{}", err.message);
    settle().await;
}

fn set_remove_error(rig: &Rig, error: Option<RemoveError>) {
    *rig.spy.remove_error.lock().unwrap() = error;
}

/// Forgetting fails on a daemon error; returns with the friend still trusted.
async fn failed_removal() -> (Rig, TempDir) {
    let (rig, dir) = started().await;
    set_remove_error(&rig, daemon_error());
    forget_fails(&rig).await;
    assert_eq!(role_of(&rig, &rig.friend).await, Some(Role::restricted()));
    (rig, dir)
}

#[tokio::test(start_paused = true)]
async fn a_failed_removal_answers_retryable_unavailable_and_is_recorded() {
    for error in [
        daemon_error(),
        Some(RemoveError::Unavailable),
        Some(RemoveError::Unsupported),
    ] {
        let (rig, dir) = started().await;
        set_remove_error(&rig, error);
        forget_fails(&rig).await;
        friend_is_due(&rig, &dir);
    }
    let (rig, _dir) = failed_removal().await;
    let lines = rig.log_lines();
    assert!(lines
        .iter()
        .all(|l| !l.contains("Alice") && !l.contains("FRIEND-0002")));
}

#[tokio::test(start_paused = true)]
async fn a_daemon_error_on_remove_is_retried_with_backoff() {
    let (rig, dir) = failed_removal().await;
    assert_eq!(rig.spy.removal_calls(), 1);
    advance(5).await;
    assert_eq!(rig.spy.removal_calls(), 2);
    advance(30).await;
    assert_eq!(rig.spy.removal_calls(), 3);
    set_remove_error(&rig, None);
    advance(59).await;
    assert_eq!(rig.spy.removal_calls(), 3);
    advance(1).await;
    assert_eq!(rig.spy.removal_calls(), 4);
    assert_eq!(role_of(&rig, &rig.friend).await, None);
    assert!(stored(&dir).is_empty());
}

#[tokio::test(start_paused = true)]
async fn an_unreachable_daemon_records_the_forget_and_the_next_session_removes_it() {
    let (rig, dir) = started().await;
    rig.net.drop_connection(&rig.me);
    settle().await;
    forget_fails(&rig).await;
    friend_is_due(&rig, &dir);
    rig.net.restore_connection(&rig.me);
    // The next session starts after 1 s, well before the 5 s retry.
    advance(1).await;
    assert_eq!(role_of(&rig, &rig.friend).await, None);
    assert!(stored(&dir).is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_daemon_without_conditional_removal_is_retried_once_it_has_it() {
    let (rig, dir) = started().await;
    rig.net.set_conditional_remove(&rig.me, false);
    forget_fails(&rig).await;
    advance(5).await;
    assert_eq!(role_of(&rig, &rig.friend).await, Some(Role::restricted()));
    friend_is_due(&rig, &dir);
    rig.net.set_conditional_remove(&rig.me, true);
    advance(30).await;
    assert_eq!(role_of(&rig, &rig.friend).await, None);
    assert!(stored(&dir).is_empty());
}

#[tokio::test(start_paused = true)]
async fn the_retry_schedule_is_5_30_60_300_900_1800_seconds() {
    assert_eq!(RETRY_BACKOFF_SECONDS, [5, 30, 60, 300, 900, 1800]);
    let (rig, _dir) = failed_removal().await;
    let mut tries = 1;
    // The last delay repeats.
    for delay in [5, 30, 60, 300, 900, 1800, 1800] {
        advance(delay - 1).await;
        assert_eq!(rig.spy.removal_calls(), tries, "before {delay} s");
        advance(1).await;
        tries += 1;
        assert_eq!(rig.spy.removal_calls(), tries, "after {delay} s");
    }
}

#[tokio::test(start_paused = true)]
async fn a_reconnect_starts_the_retry_delays_over() {
    let (rig, _dir) = failed_removal().await;
    advance(5).await;
    advance(30).await;
    assert_eq!(rig.spy.removal_calls(), 3);
    rig.net.drop_connection(&rig.me);
    settle().await;
    rig.net.restore_connection(&rig.me);
    // The next session starts after 1 s and tries at once; then 5 s again, not 300 s.
    advance(1).await;
    assert_eq!(rig.spy.removal_calls(), 4);
    advance(4).await;
    assert_eq!(rig.spy.removal_calls(), 4);
    advance(1).await;
    assert_eq!(rig.spy.removal_calls(), 5);
}

#[tokio::test(start_paused = true)]
async fn a_retrying_peer_raised_to_full_is_never_removed_and_its_record_goes() {
    let (rig, dir) = failed_removal().await;
    rig.net.set_role(&rig.me, &rig.friend, Role::full());
    set_remove_error(&rig, None);
    advance(5).await;
    assert_eq!(role_of(&rig, &rig.friend).await, Some(Role::full()));
    assert!(stored(&dir).is_empty());
    // Lowered again: the old request is not revived.
    rig.net.set_role(&rig.me, &rig.friend, Role::restricted());
    advance(3600).await;
    assert_eq!(role_of(&rig, &rig.friend).await, Some(Role::restricted()));
    assert_eq!(rig.spy.removal_calls(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_retrying_peer_removed_elsewhere_drops_its_record() {
    let (rig, dir) = failed_removal().await;
    rig.net.remove_peer(&rig.me, &rig.friend);
    set_remove_error(&rig, None);
    advance(5).await;
    assert!(stored(&dir).is_empty());
    assert_eq!(rig.spy.removal_calls(), 2);
}
