//! P2: delivery, nack, error codes, topics, roles (handover section 1), on virtual time.

mod support;

use std::time::Duration;

use lapis_p2p_friends::channel::{AppChannel, ChannelEvent, Role, SendError, SendMode, SendState};
use serde_json::json;
use support::*;
use tokio::time::Instant;

#[tokio::test(start_paused = true)]
async fn delivery_reaches_subscriber_with_same_id_and_data() {
    let t = Trio::new();
    let mut rx = t.b_listens().await;
    let sent =
        t.a.send(t.b.id(), TOPIC, payload("hi"), now())
            .await
            .unwrap();
    let got = messages(&drain(&mut rx));
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].id, sent.id);
    assert_eq!(got[0].data, payload("hi"));
    assert_eq!(got[0].device_id, *t.a.id());
    assert_eq!(got[0].topic, TOPIC);
}

#[tokio::test(start_paused = true)]
async fn delivery_returns_delivered_after_the_ack() {
    let t = Trio::new();
    let _rx = t.b_listens().await;
    let sent =
        t.a.send(t.b.id(), TOPIC, payload("x"), now())
            .await
            .unwrap();
    assert_eq!(sent.state, SendState::Delivered);
}

#[tokio::test(start_paused = true)]
async fn unknown_topic_is_minus_32005_at_once() {
    let t = Trio::new();
    let _rx = t.b_listens().await;
    let start = Instant::now();
    let err =
        t.a.send(t.b.id(), "t.none", payload("x"), now())
            .await
            .unwrap_err();
    assert_eq!(err.code(), Some(-32005));
    assert_eq!(err.reason(), Some("topic-not-available"));
    assert_eq!(start.elapsed(), Duration::ZERO);
}

#[tokio::test(start_paused = true)]
async fn forbidden_topic_is_minus_32005_with_the_same_message() {
    let t = Trio::new();
    let _rx = t.b_listens().await;
    open(&t.b, "t.priv", &[Role::full()]).await;
    let missing =
        t.a.send(t.b.id(), "t.none", payload("x"), now())
            .await
            .unwrap_err();
    let forbidden =
        t.a.send(t.b.id(), "t.priv", payload("x"), now())
            .await
            .unwrap_err();
    assert_eq!(forbidden.code(), Some(-32005));
    assert_eq!(forbidden, missing);
}

#[tokio::test(start_paused = true)]
async fn receiver_sees_a_denied_event_for_a_nacked_topic() {
    let t = Trio::new();
    open(&t.b, "t.priv", &[Role::full()]).await;
    let mut rx = listen(&t.b, &[]).await;
    let _ = t.a.send(t.b.id(), "t.priv", payload("x"), now()).await;
    let events = drain(&mut rx);
    assert_eq!(
        events,
        [ChannelEvent::Denied {
            device_id: t.a.id().clone(),
            topic: "t.priv".into()
        }]
    );
}

#[tokio::test(start_paused = true)]
async fn missing_topic_nack_does_not_wait_for_the_timeout() {
    let t = Trio::new();
    let _rx = t.b_listens().await;
    let start = Instant::now();
    // The default connect timeout is 30 s; an online peer must nack at once anyway.
    let mode = SendMode::direct();
    let err =
        t.a.send(t.b.id(), "t.none", payload("x"), mode)
            .await
            .unwrap_err();
    assert!(matches!(err, SendError::TopicUnavailable(_)));
    assert!(start.elapsed() < Duration::from_secs(1));
}

#[tokio::test(start_paused = true)]
async fn roles_filter_allows_every_paired_peer_with_that_role_now_and_later() {
    let t = Trio::new();
    let mut rx = t.b_listens().await;
    t.net.pair(&t.b, &t.c);
    t.a.send(t.b.id(), TOPIC, payload("1"), now())
        .await
        .unwrap();
    t.c.send(t.b.id(), TOPIC, payload("2"), now())
        .await
        .unwrap();
    let d = t.net.add_node("DDDD-0004");
    t.net.pair(&t.b, &d);
    d.send(t.b.id(), TOPIC, payload("3"), now()).await.unwrap();
    assert_eq!(messages(&drain(&mut rx)).len(), 3);
}

#[tokio::test(start_paused = true)]
async fn roles_filter_never_allows_an_unpaired_or_removed_peer() {
    let t = Trio::new();
    let _rx = t.b_listens().await;
    t.net.remove_peer(&t.b, &t.a);
    let err =
        t.a.send(t.b.id(), TOPIC, payload("x"), now())
            .await
            .unwrap_err();
    assert_eq!(err.code(), Some(-32005));
    // c was never paired with anyone: the sender side refuses first.
    let err =
        t.c.send(t.b.id(), TOPIC, payload("x"), now())
            .await
            .unwrap_err();
    assert_eq!(err.code(), Some(-32602));
}

#[tokio::test(start_paused = true)]
async fn allow_list_by_device_id_allows_only_listed_peers() {
    let t = Trio::new();
    t.net.pair(&t.b, &t.c);
    t.b.allow_peers("t.list", &[t.a.id().clone()]);
    let _rx = listen(&t.b, &["t.list"]).await;
    t.a.send(t.b.id(), "t.list", payload("x"), now())
        .await
        .unwrap();
    let err =
        t.c.send(t.b.id(), "t.list", payload("x"), now())
            .await
            .unwrap_err();
    assert_eq!(err.code(), Some(-32005));
    t.b.allow_all_trusted("t.list");
    // Every paired peer is trusted, restricted included.
    t.c.send(t.b.id(), "t.list", payload("x"), now())
        .await
        .unwrap();
    t.net.set_role(&t.b, &t.c, Role::full());
    t.c.send(t.b.id(), "t.list", payload("x"), now())
        .await
        .unwrap();
    // An unpaired device is never trusted.
    t.net.remove_peer(&t.b, &t.c);
    let err =
        t.c.send(t.b.id(), "t.list", payload("x"), now())
            .await
            .unwrap_err();
    assert_eq!(err.code(), Some(-32005));
}

#[tokio::test(start_paused = true)]
async fn set_topic_replaces_the_whole_entry() {
    let t = Trio::new();
    t.net.pair(&t.b, &t.c);
    t.b.allow_peers("t.list", &[t.a.id().clone()]);
    t.b.allow_all_trusted("t.list");
    let _rx = listen(&t.b, &["t.list"]).await;
    // The helper replaces the entry: the allow list and allowAllTrusted are gone.
    t.b.set_topic(spec("t.list", &[Role::full()]))
        .await
        .unwrap();
    for from in [&t.a, &t.c] {
        let err = from
            .send(t.b.id(), "t.list", payload("x"), now())
            .await
            .unwrap_err();
        assert_eq!(err.code(), Some(-32005));
    }
    t.net.set_role(&t.b, &t.a, Role::full());
    t.a.send(t.b.id(), "t.list", payload("x"), now())
        .await
        .unwrap();
}

#[tokio::test(start_paused = true)]
async fn topic_helpers_are_idempotent_and_two_apps_do_not_race() {
    let t = Trio::new();
    let one = spec("t.one", &[Role::restricted()]);
    t.b.set_topic(one.clone()).await.unwrap();
    t.b.set_topic(one.clone()).await.unwrap();
    assert_eq!(t.b.topics(), [one]);
    let two = spec("t.two", &[Role::admin(), Role::full()]);
    t.b.set_topic(two.clone()).await.unwrap();
    assert_eq!(t.b.topics().len(), 2);
    t.b.remove_topic("t.absent").await.unwrap();
    t.b.remove_topic("t.one").await.unwrap();
    t.b.remove_topic("t.one").await.unwrap();
    assert_eq!(t.b.topics(), [two]);
}

#[tokio::test(start_paused = true)]
async fn peer_not_connected_is_minus_32003() {
    let t = Trio::new();
    let _rx = t.b_listens().await;
    t.net.set_online(&t.b, false);
    let err =
        t.a.send(t.b.id(), TOPIC, payload("x"), now())
            .await
            .unwrap_err();
    assert_eq!(err.code(), Some(-32003));
    assert_eq!(err.reason(), Some("peer-not-connected"));
}

#[tokio::test(start_paused = true)]
async fn old_peer_without_a_handler_times_out_with_minus_32003_after_10_virtual_seconds() {
    let t = Trio::new();
    let _rx = t.b_listens().await;
    t.net.set_never_acks(&t.b, true);
    let start = Instant::now();
    let err =
        t.a.send(t.b.id(), TOPIC, payload("x"), now())
            .await
            .unwrap_err();
    assert_eq!(err.code(), Some(-32003));
    assert_eq!(err.reason(), Some("no-ack"));
    assert_eq!(start.elapsed(), Duration::from_secs(10));
}

#[tokio::test(start_paused = true)]
async fn unknown_peer_is_minus_32602() {
    let t = Trio::new();
    let err =
        t.a.send(t.c.id(), TOPIC, payload("x"), now())
            .await
            .unwrap_err();
    assert_eq!(err.code(), Some(-32602));
    assert_eq!(err.reason(), Some("unknown-peer"));
}

#[tokio::test(start_paused = true)]
async fn bad_topic_is_minus_32602() {
    let t = Trio::new();
    for bad in ["Bad Topic", "", "-x", &"a".repeat(65)] {
        let err =
            t.a.send(t.b.id(), bad, payload("x"), now())
                .await
                .unwrap_err();
        assert_eq!(err.code(), Some(-32602), "{bad:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn data_of_exactly_64_kib_encoded_is_accepted() {
    let t = Trio::new();
    let _rx = t.b_listens().await;
    let data = json!("x".repeat(65_534));
    assert_eq!(serde_json::to_vec(&data).unwrap().len(), 65_536);
    t.a.send(t.b.id(), TOPIC, data, now()).await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn data_of_64_kib_plus_one_is_minus_32602() {
    let t = Trio::new();
    let _rx = t.b_listens().await;
    let err =
        t.a.send(t.b.id(), TOPIC, json!("x".repeat(65_535)), now())
            .await
            .unwrap_err();
    assert_eq!(err.code(), Some(-32602));
}

#[tokio::test(start_paused = true)]
async fn peer_online_and_offline_events_follow_set_online() {
    let t = Trio::new();
    let mut rx = listen(&t.a, &[]).await;
    t.net.set_online(&t.b, false);
    t.net.set_online(&t.b, false);
    t.net.set_online(&t.b, true);
    assert_eq!(
        drain(&mut rx),
        [
            ChannelEvent::PeerOffline(t.b.id().clone()),
            ChannelEvent::PeerOnline(t.b.id().clone())
        ]
    );
}
