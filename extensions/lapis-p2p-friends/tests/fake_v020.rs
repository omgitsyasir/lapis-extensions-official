//! P2/P3: the lapis-p2p v0.2.0 alignment: connect timeout, peer-unsupported, no receiver,
//! typed reasons and receiver dedup.

mod support;

use std::time::Duration;

use lapis_p2p_friends::channel::{AppChannel, ChannelEvent, SendMode, SendState};
use support::*;
use tokio::time::Instant;

#[tokio::test(start_paused = true)]
async fn a_peer_without_app_messages_is_peer_unsupported_at_once() {
    let t = Trio::new();
    let _rx = t.b_listens().await;
    t.net.set_app_messages(&t.b, false);
    let start = Instant::now();
    let err =
        t.a.send(t.b.id(), TOPIC, payload("x"), SendMode::direct())
            .await
            .unwrap_err();
    assert_eq!(err.code(), Some(-32003));
    assert_eq!(err.reason(), Some("peer-unsupported"));
    assert_eq!(start.elapsed(), Duration::ZERO);
}

#[tokio::test(start_paused = true)]
async fn the_connect_timeout_waits_for_the_peer_to_come_online() {
    let t = Trio::new();
    let mut rx = t.b_listens().await;
    t.net.set_online(&t.b, false);
    let start = Instant::now();
    let come_back = async {
        tokio::time::sleep(Duration::from_secs(5)).await;
        t.net.set_online(&t.b, true);
    };
    let (sent, ()) = tokio::join!(
        t.a.send(t.b.id(), TOPIC, payload("x"), SendMode::direct()),
        come_back
    );
    assert_eq!(sent.unwrap().state, SendState::Delivered);
    assert!(start.elapsed() <= Duration::from_millis(5_100));
    assert_eq!(messages(&drain(&mut rx)).len(), 1);
}

#[tokio::test(start_paused = true)]
async fn the_connect_timeout_expires_and_zero_does_not_wait() {
    let t = Trio::new();
    t.net.set_online(&t.b, false);
    let start = Instant::now();
    let mode = SendMode::direct().with_connect_timeout(3);
    let err =
        t.a.send(t.b.id(), TOPIC, payload("x"), mode)
            .await
            .unwrap_err();
    assert_eq!(err.reason(), Some("peer-not-connected"));
    assert_eq!(start.elapsed(), Duration::from_secs(3));
    let start = Instant::now();
    let _ = t.a.send(t.b.id(), TOPIC, payload("x"), now()).await;
    assert_eq!(start.elapsed(), Duration::ZERO);
    // The default is 30 s.
    let _ =
        t.a.send(t.b.id(), TOPIC, payload("x"), SendMode::direct())
            .await;
    assert_eq!(start.elapsed(), Duration::from_secs(30));
}

#[tokio::test(start_paused = true)]
async fn no_live_subscription_is_a_no_receiver_nack() {
    let t = Trio::new();
    open(
        &t.b,
        TOPIC,
        &[lapis_p2p_friends::channel::Role::restricted()],
    )
    .await;
    let err =
        t.a.send(t.b.id(), TOPIC, payload("x"), now())
            .await
            .unwrap_err();
    assert_eq!(
        (err.code(), err.reason()),
        (Some(-32003), Some("no-receiver"))
    );
    // A subscription for another topic does not make a receiver.
    let _rx = listen(&t.b, &["other"]).await;
    let err =
        t.a.send(t.b.id(), TOPIC, payload("x"), now())
            .await
            .unwrap_err();
    assert_eq!(err.reason(), Some("no-receiver"));
}

#[tokio::test(start_paused = true)]
async fn a_queued_message_stays_queued_on_no_receiver_until_someone_subscribes() {
    let t = Trio::new();
    open(
        &t.b,
        TOPIC,
        &[lapis_p2p_friends::channel::Role::restricted()],
    )
    .await;
    let mut events = listen(&t.a, &[]).await;
    let sent =
        t.a.send(t.b.id(), TOPIC, payload("x"), queued(None))
            .await
            .unwrap();
    assert_eq!(sent.state, SendState::Queued);
    tokio::time::advance(Duration::from_secs(61)).await;
    settle().await;
    assert_eq!(
        t.a.pending().unwrap().len(),
        1,
        "still queued after a retry"
    );
    let mut rx = listen(&t.b, &[TOPIC]).await;
    assert_eq!(messages(&drain(&mut rx))[0].id, sent.id);
    assert_eq!(
        drain(&mut events),
        [ChannelEvent::Delivered {
            id: sent.id,
            device_id: t.b.id().clone(),
            topic: TOPIC.into()
        }]
    );
}

#[tokio::test(start_paused = true)]
async fn a_repeated_message_id_is_acknowledged_but_delivered_once() {
    let t = Trio::new();
    t.net.pair(&t.b, &t.c);
    let mut rx = t.b_listens().await;
    let mode = now();
    for _ in 0..2 {
        let sent =
            t.a.send_with_id(t.b.id(), TOPIC, payload("x"), mode, "same")
                .await
                .unwrap();
        assert_eq!(sent.state, SendState::Delivered);
    }
    // The dedup is per sending peer.
    t.c.send_with_id(t.b.id(), TOPIC, payload("x"), mode, "same")
        .await
        .unwrap();
    assert_eq!(messages(&drain(&mut rx)).len(), 2);
    // And limited to ten minutes.
    tokio::time::advance(Duration::from_secs(600)).await;
    t.a.send_with_id(t.b.id(), TOPIC, payload("x"), mode, "same")
        .await
        .unwrap();
    assert_eq!(messages(&drain(&mut rx)).len(), 1);
}

#[tokio::test(start_paused = true)]
async fn the_dedup_keeps_the_last_1024_ids_per_peer() {
    let t = Trio::new();
    let mut rx = t.b_listens().await;
    for n in 0..1100 {
        if n % 40 == 0 {
            tokio::time::advance(Duration::from_secs(1)).await;
        }
        t.a.send_with_id(t.b.id(), TOPIC, payload("x"), now(), &format!("id{n}"))
            .await
            .unwrap();
    }
    assert_eq!(messages(&drain(&mut rx)).len(), 1100);
    tokio::time::advance(Duration::from_secs(1)).await;
    t.a.send_with_id(t.b.id(), TOPIC, payload("x"), now(), "id1099")
        .await
        .unwrap();
    assert!(
        messages(&drain(&mut rx)).is_empty(),
        "recent id is a duplicate"
    );
    t.a.send_with_id(t.b.id(), TOPIC, payload("x"), now(), "id0")
        .await
        .unwrap();
    assert_eq!(
        messages(&drain(&mut rx)).len(),
        1,
        "an evicted id is new again"
    );
}
