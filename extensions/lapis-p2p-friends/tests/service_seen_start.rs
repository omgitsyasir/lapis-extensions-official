//! `friend.peerSeen` for every connected peer: after a start, on connect and reconnect.

mod support;

use std::path::PathBuf;

use lapis_p2p_friends::channel::{ChannelEvent, Pairing, RemoveError, Role};
use lapis_p2p_friends::contract::pair::PairStartParams;
use support::rig::*;
use support::*;

const FRIEND: &str = "FRIEND-0002";
const FRIEND2: &str = "FRIENDTWO-0003";
const OWN: &str = "OWN-0004";

/// (device id, online) of every `friend.peerSeen` not read yet.
fn seen_of(rig: &mut Rig) -> Vec<(String, bool)> {
    let mut seen: Vec<_> = Rig::seen(&rig.drain())
        .into_iter()
        .map(|(id, online, _)| (id, online))
        .collect();
    seen.sort();
    seen
}

fn one(id: &str, online: bool) -> [(String, bool); 1] {
    [(id.to_owned(), online)]
}

/// Started with merged events (so that a test can inject some), `friend` offline.
async fn started_with_friend_offline() -> Rig {
    let mut rig = Rig::new();
    rig.net.set_online(&rig.friend, false);
    rig.spy.merge_events();
    rig.service.start();
    settle().await;
    rig.drain();
    rig
}

#[tokio::test(start_paused = true)]
async fn after_a_restart_a_connected_restricted_friend_is_reported_again() {
    let mut rig = Rig::started().await;
    rig.drain();
    rig.restart().await;
    assert!(seen_of(&mut rig).contains(&(FRIEND.to_owned(), true)));
}

#[tokio::test(start_paused = true)]
async fn a_peer_reported_at_start_is_reported_offline_when_it_drops() {
    let mut rig = Rig::started().await;
    rig.drain();
    rig.net.set_online(&rig.friend, false);
    settle().await;
    assert_eq!(seen_of(&mut rig), one(FRIEND, false));
}

#[tokio::test(start_paused = true)]
async fn a_peer_that_connects_after_the_start_is_reported() {
    let mut rig = started_with_friend_offline().await;
    rig.net.set_online(&rig.friend, true);
    settle().await;
    assert_eq!(seen_of(&mut rig), one(FRIEND, true));
}

#[tokio::test(start_paused = true)]
async fn a_newly_paired_peer_is_reported_on_the_inviting_side() {
    let mut rig = Rig::started().await;
    rig.drain();
    let invite = rig
        .service
        .pair_start(PairStartParams { ttl_seconds: 600 })
        .await
        .unwrap();
    rig.friend2.pair_accept(&invite.pairing).await.unwrap();
    settle().await;
    assert_eq!(seen_of(&mut rig), one(FRIEND2, true));
}

#[tokio::test(start_paused = true)]
async fn a_daemon_reconnect_reports_peers_that_connected_or_dropped_meanwhile() {
    let mut rig = Rig::started().await;
    rig.drain();
    rig.net.drop_connection(&rig.me);
    settle().await;
    rig.net.set_online(&rig.friend, false);
    rig.net.pair(&rig.me, &rig.friend2);
    assert_eq!(
        seen_of(&mut rig),
        [(FRIEND.to_owned(), false), (OWN.to_owned(), false)]
    );
    rig.net.restore_connection(&rig.me);
    advance(2).await;
    assert_eq!(
        seen_of(&mut rig),
        [(FRIEND2.to_owned(), true), (OWN.to_owned(), true)]
    );
}

#[tokio::test(start_paused = true)]
async fn a_demoted_device_reported_online_is_later_reported_offline() {
    let mut rig = Rig::started().await;
    rig.drain();
    rig.net.set_role(&rig.me, &rig.own, Role::restricted());
    rig.net.set_online(&rig.own, false);
    settle().await;
    assert_eq!(seen_of(&mut rig), one(OWN, false));
}

#[tokio::test(start_paused = true)]
async fn an_event_for_an_unlisted_peer_is_not_reported() {
    let mut rig = started_with_friend_offline().await;
    rig.spy
        .inject(ChannelEvent::PeerOnline(rig.friend2.id().clone()));
    settle().await;
    assert!(seen_of(&mut rig).is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_removed_peer_is_not_reported_by_a_late_online_event() {
    let mut rig = started_with_friend_offline().await;
    let result = rig.service.forget_peer(forget(&rig.friend)).await.unwrap();
    assert!(result.removed);
    settle().await;
    rig.spy
        .inject(ChannelEvent::PeerOnline(rig.friend.id().clone()));
    settle().await;
    assert!(seen_of(&mut rig).is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_peer_list_read_before_a_removal_does_not_report_the_removed_peer() {
    let mut rig = started_with_friend_offline().await;
    let release = rig.spy.hold_peers_reply();
    rig.spy
        .inject(ChannelEvent::PeerOnline(rig.friend.id().clone()));
    settle().await;
    let result = rig.service.forget_peer(forget(&rig.friend)).await.unwrap();
    assert!(result.removed);
    release.send(()).unwrap();
    settle().await;
    assert!(seen_of(&mut rig).is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_peer_with_a_pending_forget_is_not_reported_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let mut rig = Rig::with(Options {
        state_dir: Some(PathBuf::from(dir.path())),
        ..Options::default()
    });
    rig.service.start();
    settle().await;
    *rig.spy.remove_error.lock().unwrap() = Some(RemoveError::Unavailable);
    rig.service
        .forget_peer(forget(&rig.friend))
        .await
        .unwrap_err();
    rig.restart().await;
    assert_eq!(seen_of(&mut rig), one(OWN, true));
}

#[tokio::test(start_paused = true)]
async fn a_connected_peer_is_reported_once_its_record_ends_without_a_removal() {
    let mut rig = Rig::started().await;
    *rig.spy.remove_error.lock().unwrap() = Some(RemoveError::Unavailable);
    rig.service
        .forget_peer(forget(&rig.friend))
        .await
        .unwrap_err();
    settle().await;
    rig.drain();
    // Promoted: the retry finds nothing to remove.
    rig.net.set_role(&rig.me, &rig.friend, Role::full());
    *rig.spy.remove_error.lock().unwrap() = None;
    settle().await;
    assert!(seen_of(&mut rig).is_empty(), "still pending");
    // Offline is owed even while pending; online is not said again.
    rig.net.set_online(&rig.friend, false);
    settle().await;
    assert_eq!(seen_of(&mut rig), one(FRIEND, false));
    rig.net.set_online(&rig.friend, true);
    settle().await;
    assert!(seen_of(&mut rig).is_empty(), "still pending");
    advance(5).await;
    advance(1).await;
    assert_eq!(seen_of(&mut rig), one(FRIEND, true));
}
