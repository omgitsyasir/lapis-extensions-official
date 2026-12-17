//! `friend.peerSeen` when the daemon connection or the service goes away.

mod support;

use lapis_p2p_friends::channel::{ChannelError, Role};
use support::rig::*;
use support::*;

const FRIEND: &str = "FRIEND-0002";
const OWN: &str = "OWN-0004";

/// (device id, online) of every `friend.peerSeen` not read yet, by id (stable).
fn seen_of(rig: &mut Rig) -> Vec<(String, bool)> {
    let mut seen: Vec<_> = Rig::seen(&rig.drain())
        .into_iter()
        .map(|(id, online, _)| (id, online))
        .collect();
    seen.sort_by(|a, b| a.0.cmp(&b.0));
    seen
}

fn both(online: bool) -> [(String, bool); 2] {
    [(FRIEND.to_owned(), online), (OWN.to_owned(), online)]
}

async fn started() -> Rig {
    let mut rig = Rig::started().await;
    rig.drain();
    rig
}

#[tokio::test(start_paused = true)]
async fn a_lost_connection_reports_every_online_peer_offline() {
    let mut rig = started().await;
    rig.net.drop_connection(&rig.me);
    settle().await;
    assert_eq!(seen_of(&mut rig), both(false));
    advance(60).await;
    assert!(seen_of(&mut rig).is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_session_that_cannot_start_leaves_no_peer_online() {
    for at_subscribe in [true, false] {
        let mut rig = started().await;
        if at_subscribe {
            rig.spy
                .fail_subscribe
                .store(true, std::sync::atomic::Ordering::SeqCst);
        } else {
            *rig.spy.peers_error.lock().unwrap() = Some(ChannelError::Unavailable);
        }
        rig.net.drop_connection(&rig.me);
        rig.net.restore_connection(&rig.me);
        settle().await;
        for _ in 0..5 {
            advance(30).await;
        }
        assert_eq!(seen_of(&mut rig), both(false), "{at_subscribe}");
    }
}

#[tokio::test(start_paused = true)]
async fn an_unavailable_peer_list_read_reports_offline_and_reconnects() {
    let mut rig = started().await;
    *rig.spy.peers_error.lock().unwrap() = Some(ChannelError::Unavailable);
    rig.net.set_role(&rig.me, &rig.own, Role::full());
    settle().await;
    assert_eq!(seen_of(&mut rig), both(false));
    *rig.spy.peers_error.lock().unwrap() = None;
    advance(2).await;
    assert_eq!(seen_of(&mut rig), both(true));
}

#[tokio::test(start_paused = true)]
async fn an_offline_report_that_found_no_room_is_resent_while_disconnected() {
    let mut rig = Rig::with_queue(1);
    rig.service.start();
    settle().await;
    let mut seen = Vec::new();
    for _ in 0..10 {
        seen.extend(seen_of(&mut rig));
        advance(1).await;
    }
    assert_eq!(seen.iter().filter(|s| s.1).count(), 2, "{seen:?}");
    rig.net.drop_connection(&rig.me);
    settle().await;
    let mut seen = Vec::new();
    for _ in 0..10 {
        seen.extend(seen_of(&mut rig));
        advance(1).await;
    }
    seen.sort();
    assert_eq!(seen, both(false));
}

#[tokio::test(start_paused = true)]
async fn stopping_the_service_reports_online_peers_offline() {
    let mut rig = started().await;
    rig.service.stop().await;
    assert_eq!(seen_of(&mut rig), both(false));
}

#[tokio::test(start_paused = true)]
async fn a_send_list_read_before_a_loss_does_not_report_online() {
    let mut rig = started().await;
    let release = rig.spy.hold_peers_reply();
    let service = rig.service.clone();
    let message = params(&[&rig.friend], b"x", None);
    let sending = tokio::spawn(async move { service.send(message).await });
    settle().await;
    rig.net.drop_connection(&rig.me);
    settle().await;
    release.send(()).unwrap();
    sending.await.unwrap().unwrap();
    settle().await;
    assert_eq!(seen_of(&mut rig), both(false));
}

#[tokio::test(start_paused = true)]
async fn a_send_list_read_before_a_disconnect_does_not_report_online() {
    let mut rig = started().await;
    let release = rig.spy.hold_peers_reply();
    let service = rig.service.clone();
    let message = params(&[&rig.friend], b"x", None);
    let sending = tokio::spawn(async move { service.send(message).await });
    settle().await;
    rig.net.set_online(&rig.friend, false);
    settle().await;
    release.send(()).unwrap();
    sending.await.unwrap().unwrap();
    advance(2).await;
    assert_eq!(seen_of(&mut rig), [(FRIEND.to_owned(), false)]);
}
