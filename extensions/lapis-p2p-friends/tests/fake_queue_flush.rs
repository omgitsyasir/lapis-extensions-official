//! P3 (audit fixes): the flush keeps each peer's order, retries what the receiver cannot take
//! yet, and never flushes to a peer without app messages.

mod support;

use std::time::Duration;

use lapis_p2p_friends::channel::{AppChannel, ChannelEvent, Role};
use support::*;

async fn advance(seconds: u64) {
    tokio::time::advance(Duration::from_secs(seconds)).await;
    settle().await;
}

fn bodies(rx: &mut Events) -> Vec<String> {
    messages(&drain(rx))
        .into_iter()
        .map(|m| m.data["m"].as_str().unwrap_or_default().to_owned())
        .collect()
}

#[tokio::test(start_paused = true)]
async fn a_rate_limited_flush_keeps_the_order_and_retries_after_the_window() {
    let t = Trio::new();
    let mut rx = t.b_listens().await;
    t.net.set_online(&t.b, false);
    for n in 0..60 {
        t.a.send(t.b.id(), TOPIC, payload(&n.to_string()), queued(None))
            .await
            .unwrap();
    }
    t.net.set_online(&t.b, true);
    settle().await; // the retry task starts its 60 s wait here
    let first = bodies(&mut rx);
    assert_eq!(first.len(), 50, "the window admits 50");
    assert_eq!(first[49], "49");
    assert_eq!(t.a.pending().unwrap().len(), 10, "the rest keeps its place");
    // A direct message in the same window is limited too; it cannot overtake the queue.
    let err =
        t.a.send(t.b.id(), TOPIC, payload("direct"), now())
            .await
            .unwrap_err();
    assert_eq!(err.reason(), Some("rate-limited"));
    advance(61).await;
    let rest = bodies(&mut rx);
    let want: Vec<String> = (50..60).map(|n| n.to_string()).collect();
    assert_eq!(rest, want, "retried in order");
    assert!(t.a.pending().unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn nothing_is_flushed_to_a_peer_without_app_messages_until_it_has_them() {
    let t = Trio::new();
    let mut rx = t.b_listens().await;
    let mut events = listen(&t.a, &[]).await;
    t.net.set_online(&t.b, false);
    let sent =
        t.a.send(t.b.id(), TOPIC, payload("x"), queued(None))
            .await
            .unwrap();
    t.net.set_app_messages(&t.b, false);
    t.net.set_online(&t.b, true);
    advance(180).await;
    assert!(drain(&mut rx).is_empty());
    assert_eq!(t.a.pending().unwrap().len(), 1, "kept, not dropped");
    t.net.set_app_messages(&t.b, true);
    assert_eq!(bodies(&mut rx), ["x"]);
    let delivered: Vec<_> = drain(&mut events)
        .into_iter()
        .filter(|e| matches!(e, ChannelEvent::Delivered { .. }))
        .collect();
    assert_eq!(
        delivered,
        [ChannelEvent::Delivered {
            id: sent.id,
            device_id: t.b.id().clone(),
            topic: TOPIC.into()
        }]
    );
}

#[tokio::test(start_paused = true)]
async fn a_peer_without_the_feature_does_not_lose_its_queue_to_the_ttl_early() {
    let t = Trio::new();
    open(&t.b, TOPIC, &[Role::restricted()]).await;
    t.net.set_online(&t.b, false);
    t.a.send(t.b.id(), TOPIC, payload("x"), queued(Some(100)))
        .await
        .unwrap();
    t.net.set_app_messages(&t.b, false);
    t.net.set_online(&t.b, true);
    advance(99).await;
    assert_eq!(t.a.pending().unwrap().len(), 1);
    advance(2).await;
    assert!(t.a.pending().unwrap().is_empty(), "the ttl still ends it");
}
