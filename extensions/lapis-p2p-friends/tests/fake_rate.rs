//! P3: the receiver's rate limit of 50 messages per virtual second per peer.

mod support;

use std::time::Duration;

use lapis_p2p_friends::channel::{AppChannel, Role};
use support::*;

#[tokio::test(start_paused = true)]
async fn more_than_50_messages_in_one_second_is_minus_32002() {
    let t = Trio::new();
    let _rx = t.b_listens().await;
    for n in 0..50 {
        t.a.send(t.b.id(), TOPIC, payload(&n.to_string()), now())
            .await
            .unwrap();
    }
    let err =
        t.a.send(t.b.id(), TOPIC, payload("51"), now())
            .await
            .unwrap_err();
    assert_eq!(err.code(), Some(-32002));
    assert_eq!(err.reason(), Some("rate-limited"));
}

#[tokio::test(start_paused = true)]
async fn the_window_resets_after_one_virtual_second() {
    let t = Trio::new();
    let _rx = t.b_listens().await;
    for _ in 0..50 {
        t.a.send(t.b.id(), TOPIC, payload("x"), now())
            .await
            .unwrap();
    }
    assert!(t
        .a
        .send(t.b.id(), TOPIC, payload("x"), now())
        .await
        .is_err());
    tokio::time::advance(Duration::from_millis(999)).await;
    assert!(t
        .a
        .send(t.b.id(), TOPIC, payload("x"), now())
        .await
        .is_err());
    tokio::time::advance(Duration::from_millis(1)).await;
    t.a.send(t.b.id(), TOPIC, payload("x"), now())
        .await
        .unwrap();
}

#[tokio::test(start_paused = true)]
async fn the_limit_is_per_peer_not_per_topic_pair() {
    let t = Trio::new();
    let _rx = t.b_listens().await;
    open(&t.b, "t.two", &[Role::restricted()]).await;
    let _rx2 = listen(&t.b, &["t.two"]).await;
    for _ in 0..25 {
        t.a.send(t.b.id(), TOPIC, payload("x"), now())
            .await
            .unwrap();
        t.a.send(t.b.id(), "t.two", payload("x"), now())
            .await
            .unwrap();
    }
    let err =
        t.a.send(t.b.id(), "t.two", payload("x"), now())
            .await
            .unwrap_err();
    assert_eq!(err.code(), Some(-32002));
}

#[tokio::test(start_paused = true)]
async fn other_peers_are_not_limited_by_a_noisy_one() {
    let t = Trio::new();
    t.net.pair(&t.b, &t.c);
    let _rx = t.b_listens().await;
    for _ in 0..50 {
        t.a.send(t.b.id(), TOPIC, payload("x"), now())
            .await
            .unwrap();
    }
    assert!(t
        .a
        .send(t.b.id(), TOPIC, payload("x"), now())
        .await
        .is_err());
    t.c.send(t.b.id(), TOPIC, payload("x"), now())
        .await
        .unwrap();
}
