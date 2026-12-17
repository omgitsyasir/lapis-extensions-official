//! P6: `friend.peerSeen` and its scope.

mod support;

use lapis_p2p_friends::channel::Pairing;
use lapis_p2p_friends::channel::Role;
use lapis_p2p_friends::contract::pair::PairAcceptParams;
use lapis_p2p_friends::service::Notification;
use support::rig::*;
use support::*;

const FRIEND: &str = "FRIEND-0002";
const OWN: &str = "OWN-0004";

fn seen_of(rig: &mut Rig) -> Vec<(String, bool, Option<u64>)> {
    Rig::seen(&rig.drain())
}

#[tokio::test(start_paused = true)]
async fn the_first_snapshot_covers_every_connected_peer() {
    let mut rig = Rig::started().await;
    assert_eq!(
        seen_of(&mut rig),
        [
            (FRIEND.to_owned(), true, None),
            (OWN.to_owned(), true, None)
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn a_send_adds_the_transport_and_reports_its_current_state_once() {
    let mut rig = Rig::new();
    rig.net.set_online(&rig.friend, false);
    rig.service.start();
    settle().await;
    rig.drain();
    rig.service
        .send(params(&[&rig.friend], b"x", None))
        .await
        .unwrap();
    assert_eq!(seen_of(&mut rig), [(FRIEND.to_owned(), false, None)]);
    rig.service
        .send(params(&[&rig.friend], b"y", None))
        .await
        .unwrap();
    assert!(seen_of(&mut rig).is_empty());
}

#[tokio::test(start_paused = true)]
async fn online_and_offline_events_for_in_scope_peers_are_reported() {
    let mut rig = Rig::started().await;
    rig.drain();
    rig.net.set_online(&rig.own, false);
    settle().await;
    assert_eq!(seen_of(&mut rig), [(OWN.to_owned(), false, None)]);
    rig.net.set_online(&rig.own, true);
    settle().await;
    assert_eq!(seen_of(&mut rig), [(OWN.to_owned(), true, None)]);
}

#[tokio::test(start_paused = true)]
async fn an_offline_restricted_peer_is_not_reported_until_it_connects() {
    let mut rig = Rig::new();
    rig.net.set_online(&rig.friend, false);
    rig.service.start();
    settle().await;
    assert_eq!(seen_of(&mut rig), [(OWN.to_owned(), true, None)]);
    rig.net.set_online(&rig.friend, true);
    settle().await;
    assert_eq!(seen_of(&mut rig), [(FRIEND.to_owned(), true, None)]);
}

#[tokio::test(start_paused = true)]
async fn an_unchanged_state_is_not_repeated() {
    let mut rig = Rig::started().await;
    rig.drain();
    // A peer-list change with nothing different for in-scope peers is quiet.
    rig.net.set_role(&rig.me, &rig.own, Role::full());
    rig.net.set_role(&rig.me, &rig.friend, Role::restricted());
    settle().await;
    assert!(seen_of(&mut rig).is_empty());
    rig.net.set_online(&rig.own, false);
    settle().await;
    assert_eq!(seen_of(&mut rig).len(), 1);
    // A promoted peer that was already reported is not repeated.
    rig.net.set_role(&rig.me, &rig.friend, Role::full());
    settle().await;
    assert!(seen_of(&mut rig).is_empty());
}

#[tokio::test(start_paused = true)]
async fn last_seen_is_absent_until_the_channel_supplies_it() {
    let mut rig = Rig::started().await;
    let notes = rig.drain();
    let Some(Notification::PeerSeen(seen)) = notes
        .iter()
        .find(|n| matches!(n, Notification::PeerSeen(_)))
    else {
        panic!("a peerSeen: {notes:?}");
    };
    assert_eq!(seen.last_seen_at_ms, None);
    let json = serde_json::to_value(seen).unwrap();
    assert!(
        json.get("lastSeenAtMs").is_none(),
        "absent, not null: {json}"
    );
    assert_eq!(json["online"], true);
}

#[tokio::test(start_paused = true)]
async fn last_seen_is_passed_through_when_the_channel_supplies_it() {
    let mut rig = Rig::new();
    *rig.spy.last_seen.lock().unwrap() = Some(1_700_000_123_456);
    rig.service.start();
    settle().await;
    assert_eq!(
        seen_of(&mut rig),
        [
            (FRIEND.to_owned(), true, Some(1_700_000_123_456)),
            (OWN.to_owned(), true, Some(1_700_000_123_456))
        ]
    );
    let notes = {
        *rig.spy.last_seen.lock().unwrap() = Some(1_700_000_999_000);
        rig.net.set_role(&rig.me, &rig.own, Role::full());
        settle().await;
        rig.drain()
    };
    let json = serde_json::to_value(match &notes[0] {
        Notification::PeerSeen(p) => p,
        other => panic!("{other:?}"),
    })
    .unwrap();
    assert_eq!(json["lastSeenAtMs"], 1_700_000_999_000_u64);
}

#[tokio::test(start_paused = true)]
async fn a_reconnect_sends_a_new_snapshot_of_the_in_scope_peers() {
    let mut rig = Rig::started().await;
    let _rx = rig.listen(&rig.friend).await;
    rig.service
        .send(params(&[&rig.friend], b"x", None))
        .await
        .unwrap();
    rig.drain();
    rig.net.drop_connection(&rig.me);
    rig.net.restore_connection(&rig.me);
    settle().await;
    let lost: Vec<_> = seen_of(&mut rig).into_iter().map(|s| (s.0, s.1)).collect();
    assert_eq!(lost, [(FRIEND.to_owned(), false), (OWN.to_owned(), false)]);
    advance(2).await;
    let mut ids: Vec<_> = seen_of(&mut rig)
        .into_iter()
        .map(|(id, online, _)| (id, online))
        .collect();
    ids.sort();
    assert_eq!(ids, [(FRIEND.to_owned(), true), (OWN.to_owned(), true)]);
}

#[tokio::test(start_paused = true)]
async fn an_accepted_pairing_enters_the_scope() {
    let mut rig = Rig::started().await;
    rig.drain();
    let code = rig.friend2.pair_start(600).await.unwrap();
    rig.service
        .pair_accept(PairAcceptParams { pairing: code })
        .await
        .unwrap();
    assert_eq!(
        seen_of(&mut rig),
        [("FRIENDTWO-0003".to_owned(), true, None)]
    );
    rig.net.set_online(&rig.friend2, false);
    settle().await;
    assert_eq!(
        seen_of(&mut rig),
        [("FRIENDTWO-0003".to_owned(), false, None)]
    );
}
