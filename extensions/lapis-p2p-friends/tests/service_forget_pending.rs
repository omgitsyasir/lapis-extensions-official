//! While a forget is not finished (held back or retrying) nothing is sent or queued to the
//! peer and nothing from it reaches core.

mod support;

use std::time::Duration;

use lapis_p2p_friends::channel::{AppChannel, Pairing, RemoveError, Role};
use lapis_p2p_friends::contract::forget::Cause;
use lapis_p2p_friends::contract::pair::PairAcceptParams;
use lapis_p2p_friends::contract::topics::TOPIC_FRIENDS;
use lapis_p2p_friends::contract::wrapper::encode;
use lapis_p2p_friends::contract::TransportState;
use lapis_p2p_friends::fake::FakeNode;
use lapis_p2p_friends::service::forget_store;
use support::rig::*;
use support::sends::*;
use support::*;

async fn role_of(rig: &Rig, node: &FakeNode) -> Option<Role> {
    let peers = rig.me.peers().await.unwrap();
    peers
        .into_iter()
        .find(|p| &p.device_id == node.id())
        .map(|p| p.role)
}

fn fail_removals(rig: &Rig, fail: bool) {
    *rig.spy.remove_error.lock().unwrap() = fail.then_some(RemoveError::Unavailable);
}

/// A block whose removal fails: the record stays and is retried.
async fn retrying(rig: &Rig) {
    fail_removals(rig, true);
    assert!(rig.service.forget_peer(forget(&rig.friend)).await.is_err());
    settle().await;
}

/// A friend removal held back for one queued message.
async fn deferred(rig: &Rig) {
    rig.net.set_online(&rig.friend, false);
    send(rig, Some(3600)).await;
    let held = rig.service.forget_peer(forget_remove(&rig.friend)).await;
    assert!(held.unwrap().deferred);
    settle().await;
}

async fn send(rig: &Rig, ttl: Option<u64>) -> Vec<TransportState> {
    let sent = rig.service.send(params(&[&rig.friend], b"hi", ttl)).await;
    states(&sent.unwrap())
}

async fn friend_writes(rig: &Rig) {
    rig.friend
        .send(rig.me.id(), TOPIC_FRIENDS, encode(b"hello"), now())
        .await
        .expect("the daemon takes it");
    settle().await;
}

fn said(rig: &Rig, what: &str) -> usize {
    rig.log_lines().iter().filter(|l| l.contains(what)).count()
}

#[tokio::test(start_paused = true)]
async fn send_to_a_deferred_peer_is_unreachable_and_nothing_is_sent() {
    let rig = Rig::started().await;
    deferred(&rig).await;
    let queued = rig.me.queued_ids(rig.friend.id()).await.unwrap();
    let twice = params(&[&rig.friend, &rig.friend], b"more", Some(3600));
    let result = rig.service.send(twice).await.unwrap();
    assert_eq!(states(&result), [TransportState::Unreachable; 2]);
    assert_eq!(rig.spy.sent().len(), 1);
    assert_eq!(rig.me.queued_ids(rig.friend.id()).await.unwrap(), queued);
    assert_eq!(said(&rig, "not sent to a peer that is being forgotten"), 1);
}

#[tokio::test(start_paused = true)]
async fn send_to_a_retrying_peer_is_unreachable_and_nothing_is_sent() {
    let rig = Rig::started().await;
    let mut inbox = rig.listen(&rig.friend).await;
    retrying(&rig).await;
    for ttl in [None, Some(3600)] {
        assert_eq!(send(&rig, ttl).await, [TransportState::Unreachable]);
    }
    assert!(rig.spy.sent().is_empty());
    assert!(rig.me.queued_ids(rig.friend.id()).await.unwrap().is_empty());
    assert!(bodies(&mut inbox).is_empty());
    assert_eq!(said(&rig, "not sent to a peer that is being forgotten"), 2);
}

#[tokio::test(start_paused = true)]
async fn a_message_from_a_pending_peer_never_reaches_core() {
    for held_back in [false, true] {
        let mut rig = Rig::started().await;
        if held_back {
            deferred(&rig).await;
        } else {
            retrying(&rig).await;
        }
        rig.drain();
        friend_writes(&rig).await;
        assert!(Rig::received(&rig.drain()).is_empty(), "{held_back}");
        assert_eq!(said(&rig, "from a peer that is being forgotten"), 1);
        assert_eq!(said(&rig, "FRIEND-0002"), 0);
    }
}

#[tokio::test(start_paused = true)]
async fn a_pending_peer_gets_no_peer_seen() {
    let mut rig = Rig::started().await;
    let _inbox = rig.listen(&rig.friend).await;
    send(&rig, None).await;
    settle().await;
    let seen = |rig: &mut Rig| {
        let all = Rig::seen(&rig.drain());
        all.iter().filter(|(id, ..)| id == "FRIEND-0002").count()
    };
    assert_eq!(seen(&mut rig), 1);
    // A failed removal leaves the peer in the scope.
    fail_removals(&rig, true);
    let failed = rig.service.forget_peer(forget_remove(&rig.friend)).await;
    assert!(failed.is_err());
    for online in [false, true] {
        rig.net.set_online(&rig.friend, online);
        settle().await;
    }
    rig.net.set_online(&rig.friend, false);
    send(&rig, None).await;
    friend_writes(&rig).await;
    // The one offline report that is owed; no online one.
    assert_eq!(seen(&mut rig), 1);
}

#[tokio::test(start_paused = true)]
async fn a_queued_send_in_flight_when_the_block_lands_is_never_delivered() {
    let rig = Rig::started().await;
    rig.net.set_online(&rig.friend, false);
    *rig.spy.send_delay.lock().unwrap() = Some(Duration::from_secs(10));
    let service = rig.service.clone();
    let message = params(&[&rig.friend], b"late", Some(3600));
    let sending = tokio::spawn(async move { service.send(message).await });
    settle().await;
    let release = rig.spy.hold_removes();
    let service = rig.service.clone();
    let block = forget(&rig.friend);
    let blocking = tokio::spawn(async move { service.forget_peer(block).await });
    settle().await;
    // It is queued after the cancels, while the peer is still trusted.
    advance(10).await;
    let sent = sending.await.unwrap().unwrap();
    assert_eq!(states(&sent), [TransportState::Queued]);
    assert!(rig.spy.cancelled().is_empty());

    release.send(()).unwrap();
    assert!(blocking.await.unwrap().unwrap().removed);
    let mut inbox = rig.listen(&rig.friend).await;
    rig.net.set_online(&rig.friend, true);
    advance(3600).await;
    assert!(bodies(&mut inbox).is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_message_received_while_the_block_runs_is_dropped() {
    let mut rig = Rig::started().await;
    rig.drain();
    let release = rig.spy.hold_removes();
    let service = rig.service.clone();
    let block = forget(&rig.friend);
    let blocking = tokio::spawn(async move { service.forget_peer(block).await });
    settle().await;
    assert!(!blocking.is_finished());
    friend_writes(&rig).await;
    assert!(Rig::received(&rig.drain()).is_empty());
    assert_eq!(said(&rig, "from a peer that is being forgotten"), 1);
    release.send(()).unwrap();
    assert!(blocking.await.unwrap().unwrap().removed);
}

#[tokio::test(start_paused = true)]
async fn re_pairing_cancels_a_retrying_block_and_the_peer_is_reachable_again() {
    let mut rig = Rig::started().await;
    let mut inbox = rig.listen(&rig.friend).await;
    retrying(&rig).await;
    fail_removals(&rig, false);
    let code = rig.friend.pair_start(600).await.unwrap();
    rig.service
        .pair_accept(PairAcceptParams { pairing: code })
        .await
        .unwrap();
    rig.drain();
    assert_eq!(send(&rig, None).await, [TransportState::Delivered]);
    assert_eq!(bodies(&mut inbox), [b"hi".to_vec()]);
    friend_writes(&rig).await;
    assert_eq!(Rig::received(&rig.drain()).len(), 1);
    advance(3600).await;
    assert_eq!(role_of(&rig, &rig.friend).await, Some(Role::restricted()));
    // The failed block, then the removal made before pairing.
    assert_eq!(rig.spy.removal_calls().1, 2);
}

#[tokio::test(start_paused = true)]
async fn a_forget_that_lands_before_the_spawned_send_runs_sends_nothing() {
    let rig = Rig::started().await;
    let release = rig.spy.hold_peers();
    let service = rig.service.clone();
    let message = params(&[&rig.friend], b"late", None);
    let sending = tokio::spawn(async move { service.send(message).await });
    settle().await;
    release.send(()).unwrap();
    // Tasks run in order: the send looks at the records and spawns its task, then the forget
    // is recorded, then that task runs.
    let service = rig.service.clone();
    let block = forget(&rig.friend);
    let blocking = tokio::spawn(async move { service.forget_peer(block).await });
    let sent = sending.await.unwrap().unwrap();
    assert_eq!(states(&sent), [TransportState::Unreachable]);
    assert!(rig.spy.sent().is_empty());
    assert!(blocking.await.unwrap().unwrap().removed);
}

#[tokio::test(start_paused = true)]
async fn a_pending_block_survives_a_restart_and_still_refuses_sends() {
    let dir = tempfile::tempdir().unwrap();
    let mut rig = Rig::with(Options {
        state_dir: Some(dir.path().to_path_buf()),
        ..Options::default()
    });
    rig.service.start();
    settle().await;
    retrying(&rig).await;
    rig.restart().await;
    let stored = forget_store::load(dir.path(), &|line| panic!("{line}"));
    let block = forget_store::Record::due(Cause::Block);
    assert_eq!(stored.get(rig.friend.id()), Some(&block));
    assert_eq!(send(&rig, Some(3600)).await, [TransportState::Unreachable]);
    assert!(rig.spy.sent().is_empty());
    rig.drain();
    friend_writes(&rig).await;
    assert!(Rig::received(&rig.drain()).is_empty());
}
