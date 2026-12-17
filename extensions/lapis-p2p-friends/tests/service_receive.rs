//! P6: `friend.received` against the fake network.

mod support;

use lapis_p2p_friends::channel::{AppChannel, Role};
use lapis_p2p_friends::contract::topics::{TOPIC_FRIENDS, TOPIC_OWN};
use lapis_p2p_friends::contract::wrapper::{encode, to_base64};
use lapis_p2p_friends::service::Notification;
use serde_json::json;
use support::rig::*;
use support::*;

const FRIEND: &str = "FRIEND-0002";
const OWN: &str = "OWN-0004";

async fn friend_sends(rig: &Rig, bytes: &[u8]) {
    let data = encode(bytes);
    rig.friend
        .send(rig.me.id(), TOPIC_FRIENDS, data, now())
        .await
        .expect("delivered");
    settle().await;
}

#[tokio::test(start_paused = true)]
async fn a_friends_topic_message_becomes_friend_received_with_the_same_bytes() {
    let mut rig = Rig::started().await;
    rig.drain();
    friend_sends(&rig, b"\x00\xffhello").await;
    assert_eq!(
        Rig::received(&rig.drain()),
        [(FRIEND.to_owned(), b"\x00\xffhello".to_vec())]
    );
}

#[tokio::test(start_paused = true)]
async fn an_own_topic_message_from_a_full_peer_is_forwarded() {
    let mut rig = Rig::started().await;
    rig.drain();
    rig.own
        .send(rig.me.id(), TOPIC_OWN, encode(b"fwd"), now())
        .await
        .unwrap();
    settle().await;
    assert_eq!(
        Rig::received(&rig.drain()),
        [(OWN.to_owned(), b"fwd".to_vec())]
    );
}

#[tokio::test(start_paused = true)]
async fn an_own_topic_message_from_a_restricted_peer_is_dropped() {
    let mut rig = Rig::started().await;
    // The daemon would refuse this itself; admit it here to prove the second check.
    rig.me
        .set_topic(spec(TOPIC_OWN, &[Role::restricted(), Role::full()]))
        .await
        .unwrap();
    rig.drain();
    rig.friend
        .send(rig.me.id(), TOPIC_OWN, encode(b"x"), now())
        .await
        .unwrap();
    settle().await;
    assert!(Rig::received(&rig.drain()).is_empty());
    assert!(rig
        .log_lines()
        .iter()
        .any(|l| l.contains("not an own device")));
}

#[tokio::test(start_paused = true)]
async fn a_message_on_another_topic_is_ignored() {
    let mut rig = Rig::started().await;
    rig.spy
        .subscribe_all
        .store(true, std::sync::atomic::Ordering::SeqCst);
    rig.net.drop_connection(&rig.me);
    rig.net.restore_connection(&rig.me);
    settle().await;
    advance(2).await; // the service reconnects with an unfiltered subscription
    rig.me
        .set_topic(spec("t.other", &[Role::restricted()]))
        .await
        .unwrap();
    rig.drain();
    rig.friend
        .send(rig.me.id(), "t.other", encode(b"x"), now())
        .await
        .unwrap();
    settle().await;
    assert!(Rig::received(&rig.drain()).is_empty());
    assert!(rig.log_lines().iter().any(|l| l.contains("topic")));
}

#[tokio::test(start_paused = true)]
async fn data_that_is_not_the_wrapper_is_dropped() {
    let mut rig = Rig::started().await;
    rig.drain();
    for bad in [
        json!({ "x": 1 }),
        json!({ "v": 2, "m": "AA==" }),
        json!({ "v": 1, "m": 5 }),
        json!({ "v": 1, "m": "AA==", "extra": true }),
        json!({ "v": 1, "m": "not base64!!" }),
        json!("text"),
        json!(null),
        json!([1, 2]),
    ] {
        rig.friend
            .send(rig.me.id(), TOPIC_FRIENDS, bad, now())
            .await
            .unwrap();
    }
    settle().await;
    assert!(Rig::received(&rig.drain()).is_empty());
    friend_sends(&rig, b"ok").await;
    assert_eq!(
        Rig::received(&rig.drain()).len(),
        1,
        "the service keeps running"
    );
}

#[tokio::test(start_paused = true)]
async fn a_decoded_message_over_46_kib_is_dropped() {
    let mut rig = Rig::started().await;
    rig.drain();
    let data = |len: usize| json!({ "v": 1, "m": to_base64(&vec![9u8; len]) });
    rig.friend
        .send(rig.me.id(), TOPIC_FRIENDS, data(47_105), now())
        .await
        .unwrap();
    settle().await;
    assert!(Rig::received(&rig.drain()).is_empty());
    rig.friend
        .send(rig.me.id(), TOPIC_FRIENDS, data(47_104), now())
        .await
        .unwrap();
    settle().await;
    assert_eq!(Rig::received(&rig.drain())[0].1.len(), 47_104);
}

#[tokio::test(start_paused = true)]
async fn the_transport_is_p2p_plus_the_senders_device_id() {
    let mut rig = Rig::started().await;
    rig.drain();
    friend_sends(&rig, b"x").await;
    let notes = rig.drain();
    let Some(Notification::Received(received)) = notes.first() else {
        panic!("a received notification first: {notes:?}");
    };
    assert_eq!(
        (
            received.transport.kind.as_str(),
            received.transport.id.as_str()
        ),
        ("p2p", FRIEND)
    );
    let line = serde_json::to_value(received).unwrap();
    assert_eq!(
        line,
        json!({ "transport": { "kind": "p2p", "id": FRIEND }, "message": "eA==" })
    );
}

#[tokio::test(start_paused = true)]
async fn messages_keep_their_arrival_order() {
    let mut rig = Rig::started().await;
    rig.drain();
    for n in 0..20u8 {
        friend_sends(&rig, &[n]).await;
    }
    let got: Vec<u8> = Rig::received(&rig.drain())
        .iter()
        .map(|(_, b)| b[0])
        .collect();
    assert_eq!(got, (0..20).collect::<Vec<u8>>());
}

#[tokio::test(start_paused = true)]
async fn a_full_notification_queue_drops_the_newest_and_logs_a_count() {
    let mut rig = Rig::with_queue(3);
    rig.service.start();
    settle().await;
    rig.drain();
    for n in 0..6u8 {
        friend_sends(&rig, &[n]).await;
    }
    let notes = rig.drain();
    assert_eq!(notes.len(), 3, "the queue holds three");
    let got: Vec<u8> = Rig::received(&notes).iter().map(|(_, b)| b[0]).collect();
    assert!(
        got.len() >= 2 && got == (0..got.len() as u8).collect::<Vec<u8>>(),
        "the oldest stay: {got:?}"
    );
    // A received message offers no new peerSeen here: the sender was reported at start.
    let last = rig
        .log_lines()
        .into_iter()
        .rfind(|l| l.contains("dropped"))
        .unwrap();
    assert!(last.contains("4 notification"), "{last}");
    friend_sends(&rig, b"after").await;
    assert_eq!(
        Rig::received(&rig.drain()).len(),
        1,
        "it recovers once the host reads"
    );
}

#[tokio::test(start_paused = true)]
async fn a_received_message_adds_the_sender_to_the_peer_seen_scope() {
    let mut rig = Rig::started().await;
    rig.net.set_online(&rig.friend2, false);
    rig.net.pair(&rig.me, &rig.friend2);
    let _rx = rig.listen(&rig.friend2).await;
    settle().await;
    rig.drain();
    assert!(Rig::seen(&rig.drain()).is_empty(), "not in scope yet");
    rig.net.set_online(&rig.friend2, true);
    rig.friend2
        .send(rig.me.id(), TOPIC_FRIENDS, encode(b"x"), now())
        .await
        .unwrap();
    settle().await;
    assert_eq!(
        Rig::seen(&rig.drain()),
        [("FRIENDTWO-0003".to_owned(), true, None)]
    );
    rig.net.set_online(&rig.friend2, false);
    settle().await;
    assert_eq!(
        Rig::seen(&rig.drain()),
        [("FRIENDTWO-0003".to_owned(), false, None)]
    );
}

#[tokio::test(start_paused = true)]
async fn received_bytes_and_peer_names_are_never_logged() {
    let mut rig = Rig::started().await;
    rig.drain();
    let secret = b"SECRET-PAYLOAD-9f3a";
    friend_sends(&rig, secret).await;
    for bad in [
        json!({ "v": 1, "m": "SECRET-PAYLOAD-9f3a", "extra": 1 }),
        json!({ "v": 9, "m": to_base64(secret) }),
        json!("SECRET-PAYLOAD-9f3a"),
    ] {
        rig.friend
            .send(rig.me.id(), TOPIC_FRIENDS, bad, now())
            .await
            .unwrap();
    }
    rig.friend
        .send(rig.me.id(), TOPIC_OWN, encode(secret), now())
        .await
        .ok();
    settle().await;
    assert!(!rig.log_lines().is_empty(), "the drops are logged");
    for line in rig.log_lines() {
        for needle in [
            "SECRET",
            &to_base64(secret),
            "device FRIEND-0002",
            "device OWN-0004",
        ] {
            assert!(!line.contains(needle), "{line:?} contains {needle:?}");
        }
    }
}
