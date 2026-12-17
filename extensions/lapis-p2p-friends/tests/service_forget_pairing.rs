//! A block asked while `friend.pairAccept` runs, or a record it must leave alone: a pairing
//! never ends a block, and lifting one cancels nothing of a peer that is not `restricted`.

mod support;

use lapis_p2p_friends::channel::{AppChannel, ChannelError, Pairing, RemoveError, Role};
use lapis_p2p_friends::contract::forget::{Cause, ForgetPeerResult};
use lapis_p2p_friends::contract::pair::PairAcceptParams;
use lapis_p2p_friends::error::ErrorCode;
use lapis_p2p_friends::fake::FakeNode;
use lapis_p2p_friends::service::forget_store::{self, Record};
use support::rig::*;
use support::*;

async fn role_of(rig: &Rig, node: &FakeNode) -> Option<Role> {
    let peers = rig.me.peers().await.unwrap();
    let found = peers.into_iter().find(|p| &p.device_id == node.id());
    found.map(|p| p.role)
}

async fn queued_for_friend(rig: &Rig) -> Vec<String> {
    rig.me.queued_ids(rig.friend.id()).await.unwrap()
}

/// Queues one message for the offline `friend`.
async fn queue_one(rig: &Rig) -> Vec<String> {
    rig.net.set_online(&rig.friend, false);
    let message = params(&[&rig.friend], b"bye", Some(3600));
    rig.service.send(message).await.unwrap();
    settle().await;
    let ids = queued_for_friend(rig).await;
    assert_eq!(ids.len(), 1);
    ids
}

/// A started rig whose `remove` of the friend is held back for one queued message.
async fn held_back(options: Options) -> (Rig, Vec<String>) {
    let rig = Rig::with(options);
    rig.service.start();
    settle().await;
    let ids = queue_one(&rig).await;
    let held = ForgetPeerResult {
        removed: false,
        deferred: true,
    };
    let result = rig.service.forget_peer(forget_remove(&rig.friend)).await;
    assert_eq!(result.unwrap(), held);
    settle().await;
    (rig, ids)
}

async fn friend_invite(rig: &Rig) -> PairAcceptParams {
    let pairing = rig.friend.pair_start(600).await.unwrap();
    PairAcceptParams { pairing }
}

/// Accepts the friend's invite; a block is asked and dropped while the old pairing is removed.
async fn accept_overtaken_by_a_dropped_block(rig: &Rig) {
    let invite = friend_invite(rig).await;
    let release = rig.spy.hold_removes();
    let accept = rig.service.pair_accept(invite);
    let meanwhile = async {
        settle().await;
        drop(rig.service.forget_peer(forget(&rig.friend)));
        release.send(()).unwrap();
    };
    let (accepted, ()) = tokio::join!(accept, meanwhile);
    accepted.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_block_while_an_invite_lifts_a_held_back_remove_still_cancels_and_removes() {
    let (rig, ids) = held_back(Options::default()).await;
    accept_overtaken_by_a_dropped_block(&rig).await;
    assert_eq!(rig.spy.cancelled(), ids);
    advance(5).await;
    assert_eq!(role_of(&rig, &rig.friend).await, None);
}

#[tokio::test(start_paused = true)]
async fn a_dropped_block_during_pair_accept_survives_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let options = Options {
        state_dir: Some(dir.path().to_path_buf()),
        ..Options::default()
    };
    let (mut rig, _) = held_back(options).await;
    // Stopped: no event and no retry, so only `pair_accept` can end the record.
    rig.service.stop().await;
    accept_overtaken_by_a_dropped_block(&rig).await;
    let stored = forget_store::load(dir.path(), &|line| panic!("{line}"));
    assert_eq!(
        stored.into_values().collect::<Vec<_>>(),
        [Record::due(Cause::Block)]
    );
    assert_eq!(role_of(&rig, &rig.friend).await, Some(Role::restricted()));
    rig.restart().await;
    assert_eq!(role_of(&rig, &rig.friend).await, None);
}

#[tokio::test(start_paused = true)]
async fn a_dropped_block_asked_while_pair_accept_waits_its_turn_is_not_lost() {
    let (rig, _) = held_back(Options::default()).await;
    let code = rig.friend2.pair_start(600).await.unwrap();
    let first = PairAcceptParams { pairing: code };
    let second = friend_invite(&rig).await;
    // The first accept stops while it holds the turn.
    let release = rig.spy.hold_peers();
    let meanwhile = async {
        settle().await;
        drop(rig.service.forget_peer(forget(&rig.friend)));
        release.send(()).unwrap();
    };
    let (one, two, ()) = tokio::join!(
        rig.service.pair_accept(first),
        rig.service.pair_accept(second),
        meanwhile
    );
    one.unwrap();
    two.unwrap();
    advance(5).await;
    assert_eq!(role_of(&rig, &rig.friend).await, None);
}

#[tokio::test(start_paused = true)]
async fn a_block_during_the_role_read_of_a_lift_cancels_before_the_removal() {
    let (rig, ids) = held_back(Options::default()).await;
    let invite = friend_invite(&rig).await;
    *rig.spy.remove_error.lock().unwrap() = Some(RemoveError::Unavailable);
    let release = rig.spy.hold_snapshots();
    let accept = rig.service.pair_accept(invite);
    let meanwhile = async {
        settle().await;
        drop(rig.service.forget_peer(forget(&rig.friend)));
        release.send(()).unwrap();
    };
    let (accepted, ()) = tokio::join!(accept, meanwhile);
    assert_eq!(accepted.unwrap_err().code, ErrorCode::Unavailable);
    assert_eq!(rig.spy.cancelled(), ids);
}

#[tokio::test(start_paused = true)]
async fn a_running_remove_overtaken_by_a_block_holds_the_peer_off_before_removing() {
    let mut rig = Rig::started().await;
    let ids = queue_one(&rig).await;
    *rig.spy.cancel_error.lock().unwrap() = Some(ChannelError::Unavailable);
    *rig.spy.remove_error.lock().unwrap() = Some(RemoveError::Unavailable);
    let release = rig.spy.hold_snapshots();
    let running = tokio::spawn(rig.service.forget_peer(forget_remove(&rig.friend)));
    settle().await;
    drop(rig.service.forget_peer(forget(&rig.friend)));
    release.send(()).unwrap();
    assert!(running.await.unwrap().is_err());
    // Cancelled although the removal failed: before it, not after.
    assert_eq!(rig.spy.cancelled(), ids);
    // It left the peerSeen scope: with the record gone, its state is still not reported.
    rig.net.set_role(&rig.me, &rig.friend, Role::new("guest"));
    advance(5).await;
    rig.drain();
    rig.net.set_online(&rig.friend, true);
    settle().await;
    let seen = Rig::seen(&rig.drain());
    assert!(seen.iter().all(|s| s.0 != "FRIEND-0002"), "{seen:?}");
}

#[tokio::test(start_paused = true)]
async fn lifting_a_block_of_a_peer_that_is_not_restricted_cancels_nothing() {
    let rig = Rig::started().await;
    let ids = queue_one(&rig).await;
    *rig.spy.cancel_error.lock().unwrap() = Some(ChannelError::Unavailable);
    *rig.spy.remove_error.lock().unwrap() = Some(RemoveError::Unavailable);
    assert!(rig.service.forget_peer(forget(&rig.friend)).await.is_err());
    let before = rig.spy.cancelled();
    rig.net.set_role(&rig.me, &rig.friend, Role::full());
    let invite = friend_invite(&rig).await;
    // Still trusted, so the daemon refuses the pairing.
    let err = rig.service.pair_accept(invite).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::PairFailed);
    assert_eq!(rig.spy.cancelled(), before);
    assert_eq!(queued_for_friend(&rig).await, ids);
}
