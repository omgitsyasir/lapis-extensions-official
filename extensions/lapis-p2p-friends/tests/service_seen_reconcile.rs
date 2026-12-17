//! `friend.peerSeen` for peers that leave the list, are being forgotten or could not be read.

mod support;

use lapis_p2p_friends::channel::{ChannelError, ChannelEvent, RemoveError};
use support::rig::*;
use support::*;

const FRIEND: &str = "FRIEND-0002";
const OWN: &str = "OWN-0004";

/// (device id, online) of every `friend.peerSeen` not read yet.
fn seen_of(rig: &mut Rig) -> Vec<(String, bool)> {
    Rig::seen(&rig.drain())
        .into_iter()
        .map(|(id, online, _)| (id, online))
        .collect()
}

fn one(id: &str, online: bool) -> [(String, bool); 1] {
    [(id.to_owned(), online)]
}

async fn started() -> Rig {
    let mut rig = Rig::started().await;
    rig.drain();
    rig
}

#[tokio::test(start_paused = true)]
async fn a_peer_removed_while_disconnected_is_reported_offline_only_once() {
    let mut rig = started().await;
    rig.net.drop_connection(&rig.me);
    settle().await;
    let lost = seen_of(&mut rig);
    assert_eq!(lost.iter().filter(|s| s.0 == FRIEND && !s.1).count(), 1);
    rig.net.remove_peer(&rig.me, &rig.friend);
    rig.net.restore_connection(&rig.me);
    advance(2).await;
    assert_eq!(seen_of(&mut rig), one(OWN, true));
}

#[tokio::test(start_paused = true)]
async fn a_peer_removed_by_config_without_a_disconnect_is_reported_offline() {
    let mut rig = started().await;
    rig.net.remove_peer(&rig.me, &rig.friend);
    settle().await;
    assert_eq!(seen_of(&mut rig), one(FRIEND, false));
}

#[tokio::test(start_paused = true)]
async fn a_late_online_event_for_a_config_removed_peer_is_not_reported() {
    let mut rig = Rig::new();
    rig.spy.merge_events();
    rig.service.start();
    settle().await;
    rig.net.remove_peer(&rig.me, &rig.friend);
    settle().await;
    rig.drain();
    rig.spy
        .inject(ChannelEvent::PeerOnline(rig.friend.id().clone()));
    settle().await;
    assert!(seen_of(&mut rig).is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_forgotten_online_peer_is_reported_offline_once() {
    let mut rig = started().await;
    let result = rig.service.forget_peer(forget(&rig.friend)).await.unwrap();
    assert!(result.removed);
    advance(5).await;
    assert_eq!(seen_of(&mut rig), one(FRIEND, false));
}

#[tokio::test(start_paused = true)]
async fn a_blocked_pending_peer_that_disconnects_is_reported_offline() {
    let mut rig = started().await;
    *rig.spy.remove_error.lock().unwrap() = Some(RemoveError::Unavailable);
    rig.service
        .forget_peer(forget(&rig.friend))
        .await
        .unwrap_err();
    settle().await;
    assert!(seen_of(&mut rig).is_empty());
    rig.net.set_online(&rig.friend, false);
    settle().await;
    assert_eq!(seen_of(&mut rig), one(FRIEND, false));
}

#[tokio::test(start_paused = true)]
async fn a_held_back_peer_is_offline_after_a_loss_and_not_online_again_while_pending() {
    let mut rig = started().await;
    // Topics but no subscription: the queued message stays queued and holds the removal back.
    drop(rig.listen(&rig.friend).await);
    rig.service
        .send(params(&[&rig.friend], b"x", Some(3600)))
        .await
        .unwrap();
    let held = rig
        .service
        .forget_peer(forget_remove(&rig.friend))
        .await
        .unwrap();
    assert!(held.deferred);
    settle().await;
    assert!(seen_of(&mut rig).is_empty());
    rig.net.drop_connection(&rig.me);
    settle().await;
    let lost = seen_of(&mut rig);
    assert!(lost.contains(&(FRIEND.to_owned(), false)), "{lost:?}");
    rig.net.restore_connection(&rig.me);
    advance(2).await;
    assert_eq!(seen_of(&mut rig), one(OWN, true));
}

#[tokio::test(start_paused = true)]
async fn a_failed_peer_list_read_is_retried() {
    let mut rig = started().await;
    *rig.spy.peers_error.lock().unwrap() = Some(ChannelError::Failed {
        code: -32000,
        message: "refused".into(),
    });
    rig.net.remove_peer(&rig.me, &rig.friend);
    settle().await;
    assert!(seen_of(&mut rig).is_empty());
    *rig.spy.peers_error.lock().unwrap() = None;
    advance(1).await;
    assert_eq!(seen_of(&mut rig), one(FRIEND, false));
}
