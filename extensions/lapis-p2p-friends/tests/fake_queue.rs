//! P3: the queue with TTL, delivered and expired events, pending and cancel.

mod support;

use std::time::Duration;

use lapis_p2p_friends::channel::{AppChannel, ChannelEvent, Role, SendState};
use serde_json::json;
use support::*;

/// `b` listens on every topic and is then taken offline.
async fn offline_b(t: &Trio) -> Events {
    open(&t.b, TOPIC, &[Role::restricted()]).await;
    let rx = listen(&t.b, &[]).await;
    t.net.set_online(&t.b, false);
    rx
}

async fn advance(seconds: u64) {
    tokio::time::advance(Duration::from_secs(seconds)).await;
    settle().await;
}

#[tokio::test(start_paused = true)]
async fn queue_holds_a_message_for_an_offline_peer_and_returns_queued() {
    let t = Trio::new();
    let mut rx = offline_b(&t).await;
    let sent =
        t.a.send(t.b.id(), TOPIC, payload("1"), queued(None))
            .await
            .unwrap();
    assert_eq!(sent.state, SendState::Queued);
    assert_eq!(t.a.pending().unwrap().len(), 1);
    assert!(drain(&mut rx).is_empty());
}

#[tokio::test(start_paused = true)]
async fn queued_messages_arrive_in_order_after_reconnect() {
    let t = Trio::new();
    let mut rx = offline_b(&t).await;
    let mut ids = Vec::new();
    for n in ["1", "2", "3"] {
        ids.push(
            t.a.send(t.b.id(), TOPIC, payload(n), queued(None))
                .await
                .unwrap()
                .id,
        );
    }
    t.net.set_online(&t.b, true);
    let got = messages(&drain(&mut rx));
    assert_eq!(got.iter().map(|m| m.id.clone()).collect::<Vec<_>>(), ids);
    assert_eq!(
        got.iter().map(|m| m.data.clone()).collect::<Vec<_>>(),
        [payload("1"), payload("2"), payload("3")]
    );
    assert!(t.a.pending().unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn sender_gets_delivered_events_after_reconnect() {
    let t = Trio::new();
    let _rx = offline_b(&t).await;
    let mut events = listen(&t.a, &[]).await;
    let one =
        t.a.send(t.b.id(), TOPIC, payload("1"), queued(None))
            .await
            .unwrap()
            .id;
    let two =
        t.a.send(t.b.id(), TOPIC, payload("2"), queued(None))
            .await
            .unwrap()
            .id;
    t.net.set_online(&t.b, true);
    let delivered: Vec<_> = drain(&mut events)
        .into_iter()
        .filter(|e| matches!(e, ChannelEvent::Delivered { .. }))
        .collect();
    let to = t.b.id().clone();
    assert_eq!(
        delivered,
        [
            ChannelEvent::Delivered {
                id: one,
                device_id: to.clone(),
                topic: TOPIC.into()
            },
            ChannelEvent::Delivered {
                id: two,
                device_id: to,
                topic: TOPIC.into()
            },
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn ttl_expiry_emits_expired_and_the_message_never_arrives() {
    let t = Trio::new();
    let mut rx = offline_b(&t).await;
    let mut events = listen(&t.a, &[]).await;
    let id =
        t.a.send(t.b.id(), TOPIC, payload("1"), queued(Some(10)))
            .await
            .unwrap()
            .id;
    advance(9).await;
    assert!(drain(&mut events).is_empty());
    advance(1).await;
    assert_eq!(
        drain(&mut events),
        [ChannelEvent::Expired {
            id,
            device_id: t.b.id().clone(),
            topic: TOPIC.into(),
            reason: "ttl".into()
        }]
    );
    t.net.set_online(&t.b, true);
    assert!(messages(&drain(&mut rx)).is_empty());
    assert!(t.a.pending().unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn default_ttl_is_86400_and_604800_is_accepted() {
    let t = Trio::new();
    let _rx = offline_b(&t).await;
    t.a.send(t.b.id(), TOPIC, payload("d"), queued(None))
        .await
        .unwrap();
    t.a.send(t.b.id(), TOPIC, payload("w"), queued(Some(604_800)))
        .await
        .unwrap();
    advance(86_399).await;
    assert_eq!(t.a.pending().unwrap().len(), 2);
    advance(1).await;
    let left = t.a.pending().unwrap();
    assert_eq!(left.len(), 1, "only the week-long message is left");
}

#[tokio::test(start_paused = true)]
async fn ttl_over_604800_is_minus_32602() {
    let t = Trio::new();
    let _rx = offline_b(&t).await;
    for bad in [0, 604_801] {
        let err =
            t.a.send(t.b.id(), TOPIC, payload("x"), queued(Some(bad)))
                .await
                .unwrap_err();
        assert_eq!(err.code(), Some(-32602), "{bad}");
    }
}

#[tokio::test(start_paused = true)]
async fn queue_full_by_message_count_is_minus_32002() {
    let t = Trio::new();
    let _rx = offline_b(&t).await;
    for n in 0..256 {
        t.a.send(t.b.id(), TOPIC, payload(&n.to_string()), queued(None))
            .await
            .unwrap();
    }
    let err =
        t.a.send(t.b.id(), TOPIC, payload("x"), queued(None))
            .await
            .unwrap_err();
    assert_eq!(err.code(), Some(-32002));
    assert_eq!(err.reason(), Some("queue-full"));
}

#[tokio::test(start_paused = true)]
async fn queue_full_by_bytes_is_minus_32002() {
    let t = Trio::new();
    let _rx = offline_b(&t).await;
    let big = json!("x".repeat(60_000));
    for _ in 0..69 {
        t.a.send(t.b.id(), TOPIC, big.clone(), queued(None))
            .await
            .unwrap();
    }
    let err =
        t.a.send(t.b.id(), TOPIC, big, queued(None))
            .await
            .unwrap_err();
    assert_eq!(err.code(), Some(-32002));
    // A small message still fits.
    t.a.send(t.b.id(), TOPIC, payload("s"), queued(None))
        .await
        .unwrap();
}

#[tokio::test(start_paused = true)]
async fn pending_lists_queued_messages_and_cancel_removes_one() {
    let t = Trio::new();
    let mut rx = offline_b(&t).await;
    let one =
        t.a.send(t.b.id(), TOPIC, payload("1"), queued(None))
            .await
            .unwrap()
            .id;
    let two =
        t.a.send(t.b.id(), TOPIC, payload("2"), queued(None))
            .await
            .unwrap()
            .id;
    let pending = t.a.pending().unwrap();
    assert_eq!(
        pending.iter().map(|p| p.id.clone()).collect::<Vec<_>>(),
        [one.clone(), two.clone()]
    );
    assert_eq!(pending[0].device_id, *t.b.id());
    assert_eq!(pending[0].topic, TOPIC);
    t.a.cancel(&one).unwrap();
    assert_eq!(t.a.pending().unwrap().len(), 1);
    t.net.set_online(&t.b, true);
    let got = messages(&drain(&mut rx));
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].id, two);
}

#[tokio::test(start_paused = true)]
async fn cancel_of_an_unknown_id_is_minus_32602() {
    let t = Trio::new();
    let err = t.a.cancel("nope").unwrap_err();
    assert_eq!(err.code(), Some(-32602));
    assert_eq!(err.reason(), Some("not-found"));
}

#[tokio::test(start_paused = true)]
async fn queue_true_with_the_peer_online_delivers_directly() {
    let t = Trio::new();
    let mut rx = t.b_listens().await;
    let sent =
        t.a.send(t.b.id(), TOPIC, payload("1"), queued(None))
            .await
            .unwrap();
    assert_eq!(sent.state, SendState::Delivered);
    assert_eq!(messages(&drain(&mut rx)).len(), 1);
    assert!(t.a.pending().unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn queueing_to_a_peer_that_denies_the_topic_still_fails_when_it_comes_back() {
    let t = Trio::new();
    let mut rx = offline_b(&t).await;
    open(&t.b, "t.priv", &[Role::full()]).await;
    let mut events = listen(&t.a, &[]).await;
    let id =
        t.a.send(t.b.id(), "t.priv", payload("1"), queued(None))
            .await
            .unwrap()
            .id;
    t.net.set_online(&t.b, true);
    let got = drain(&mut rx);
    assert!(messages(&got).is_empty());
    assert!(got.contains(&ChannelEvent::Denied {
        device_id: t.a.id().clone(),
        topic: "t.priv".into()
    }));
    let expired: Vec<_> = drain(&mut events)
        .into_iter()
        .filter(|e| matches!(e, ChannelEvent::Expired { .. }))
        .collect();
    assert_eq!(
        expired,
        [ChannelEvent::Expired {
            id,
            device_id: t.b.id().clone(),
            topic: "t.priv".into(),
            reason: "topic not available".into()
        }]
    );
    assert!(t.a.pending().unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_week_of_virtual_time_passes_instantly() {
    let t = Trio::new();
    let _rx = offline_b(&t).await;
    let mut events = listen(&t.a, &[]).await;
    t.a.send(t.b.id(), TOPIC, payload("1"), queued(Some(604_800)))
        .await
        .unwrap();
    let start = tokio::time::Instant::now();
    advance(604_800).await;
    assert_eq!(start.elapsed(), Duration::from_secs(604_800));
    assert!(matches!(
        drain(&mut events)[..],
        [ChannelEvent::Expired { .. }]
    ));
}
