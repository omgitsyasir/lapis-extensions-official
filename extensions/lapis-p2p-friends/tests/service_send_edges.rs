//! P5: `friend.send` edge cases: unreachable results, ordering, deadlines.

mod support;

use std::time::Duration;

use lapis_p2p_friends::contract::TransportId;
use lapis_p2p_friends::contract::TransportState::{Delivered, Unreachable};
use lapis_p2p_friends::error::ErrorCode;
use support::rig::*;
use support::sends::*;
use support::*;
use tokio::time::Instant;

#[tokio::test(start_paused = true)]
async fn a_foreign_transport_kind_is_unreachable_without_a_send() {
    let (rig, _one, _two) = two_friends().await;
    let mut p = params(&[&rig.friend], b"x", None);
    p.transport_ids.push(TransportId {
        kind: "matrix".into(),
        id: rig.friend.id().to_string(),
    });
    let result = rig.service.send(p).await.unwrap();
    assert_eq!(states(&result), [Delivered, Unreachable]);
    assert_eq!(rig.spy.sent().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn an_invalid_or_unpaired_device_id_is_unreachable() {
    let (rig, _one, _two) = two_friends().await;
    let stranger = rig.net.add_node("STRANGER-0009");
    let mut p = params(&[&stranger], b"x", None);
    p.transport_ids.push(TransportId {
        kind: "p2p".into(),
        id: "not a device id".into(),
    });
    let result = rig.service.send(p).await.unwrap();
    assert_eq!(states(&result), [Unreachable, Unreachable]);
    assert!(
        rig.spy.sent().is_empty(),
        "nothing is sent to an unknown device"
    );
}

#[tokio::test(start_paused = true)]
async fn p2p_32003_32005_and_32002_all_become_unreachable() {
    let rig = Rig::started().await;
    rig.net.pair(&rig.me, &rig.friend2);
    // -32003: offline. -32005: the friend has no topic for us.
    rig.net.set_online(&rig.friend, false);
    let offline = rig
        .service
        .send(params(&[&rig.friend], b"x", None))
        .await
        .unwrap();
    let denied = rig
        .service
        .send(params(&[&rig.friend2], b"x", None))
        .await
        .unwrap();
    assert_eq!(states(&offline), [Unreachable]);
    assert_eq!(states(&denied), [Unreachable]);
    // -32002: over the receiver's rate.
    let _rx = rig.listen(&rig.friend2).await;
    let mut last = Delivered;
    for _ in 0..51 {
        last = states(
            &rig.service
                .send(params(&[&rig.friend2], b"x", None))
                .await
                .unwrap(),
        )[0];
    }
    assert_eq!(last, Unreachable);
}

#[tokio::test(start_paused = true)]
async fn duplicate_transports_are_sent_once_and_answered_once_per_entry() {
    let (rig, mut one, _two) = two_friends().await;
    let result = rig
        .service
        .send(params(
            &[&rig.friend, &rig.friend2, &rig.friend],
            b"x",
            None,
        ))
        .await
        .unwrap();
    assert_eq!(result.results.len(), 3);
    assert_eq!(states(&result), [Delivered, Delivered, Delivered]);
    assert_eq!(rig.spy.sent().len(), 2);
    assert_eq!(bodies(&mut one).len(), 1);
}

#[tokio::test(start_paused = true)]
async fn results_keep_request_order_when_sends_finish_out_of_order() {
    let (rig, _one, _two) = two_friends().await;
    // friend2 never acknowledges: it finishes 10 s after friend.
    rig.net.set_never_acks(&rig.friend2, true);
    let result = rig
        .service
        .send(params(&[&rig.friend2, &rig.friend], b"x", None))
        .await
        .unwrap();
    assert_eq!(states(&result), [Unreachable, Delivered]);
    assert_eq!(result.results[0].transport, transport(&rig.friend2));
}

#[tokio::test(start_paused = true)]
async fn more_than_32_transports_is_a_bad_request() {
    let (rig, _one, _two) = two_friends().await;
    let many: Vec<&_> = std::iter::repeat_n(&rig.friend, 33).collect();
    let err = rig
        .service
        .send(params(&many, b"x", None))
        .await
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::BadRequest);
    let ok: Vec<&_> = std::iter::repeat_n(&rig.friend, 32).collect();
    assert_eq!(
        rig.service
            .send(params(&ok, b"x", None))
            .await
            .unwrap()
            .results
            .len(),
        32
    );
}

#[tokio::test(start_paused = true)]
async fn message_bytes_pass_through_untouched_even_when_they_look_like_json() {
    let (rig, mut one, _two) = two_friends().await;
    for bytes in [&br#"{"v":1,"m":"x"}"#[..], &[0u8, 255, 10, 13][..], b""] {
        rig.service
            .send(params(&[&rig.friend], bytes, None))
            .await
            .unwrap();
        assert_eq!(bodies(&mut one), [bytes.to_vec()]);
    }
}

#[tokio::test(start_paused = true)]
async fn without_app_messages_every_send_is_unreachable() {
    let rig = Rig::new();
    let _rx = rig.listen(&rig.friend).await;
    rig.net.set_app_messages(&rig.me, false);
    rig.service.start();
    settle().await;
    let result = rig
        .service
        .send(params(&[&rig.friend, &rig.own], b"x", Some(60)))
        .await
        .unwrap();
    assert_eq!(states(&result), [Unreachable, Unreachable]);
    assert!(rig.spy.sent().is_empty());
}

#[tokio::test(start_paused = true)]
async fn with_the_daemon_down_every_send_is_unreachable() {
    let rig = Rig::new();
    // Not started yet: nothing is ready.
    let result = rig
        .service
        .send(params(&[&rig.friend], b"x", None))
        .await
        .unwrap();
    assert_eq!(states(&result), [Unreachable]);
    rig.service.start();
    settle().await;
    let _rx = rig.listen(&rig.friend).await;
    assert_eq!(
        states(
            &rig.service
                .send(params(&[&rig.friend], b"x", None))
                .await
                .unwrap()
        ),
        [Delivered]
    );
    rig.net.drop_connection(&rig.me);
    settle().await;
    let result = rig
        .service
        .send(params(&[&rig.friend], b"x", None))
        .await
        .unwrap();
    assert_eq!(states(&result), [Unreachable]);
}

#[tokio::test(start_paused = true)]
async fn a_slow_transport_does_not_delay_the_others_beyond_its_own_timeout() {
    let (rig, _one, mut two) = two_friends().await;
    rig.net.set_never_acks(&rig.friend, true);
    let start = Instant::now();
    let result = rig
        .service
        .send(params(&[&rig.friend, &rig.friend2], b"x", None))
        .await
        .unwrap();
    assert_eq!(states(&result), [Unreachable, Delivered]);
    // Concurrent: the request took the slow one's 10 s, not a sum.
    assert_eq!(start.elapsed(), Duration::from_secs(10));
    assert_eq!(bodies(&mut two).len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_send_that_never_finishes_is_unreachable_after_45_seconds() {
    let (rig, _one, _two) = two_friends().await;
    *rig.spy.send_delay.lock().unwrap() = Some(Duration::from_secs(1_000));
    let start = Instant::now();
    let result = rig
        .service
        .send(params(&[&rig.friend, &rig.friend2], b"x", None))
        .await
        .unwrap();
    assert_eq!(states(&result), [Unreachable, Unreachable]);
    assert_eq!(start.elapsed(), Duration::from_secs(45));
}
