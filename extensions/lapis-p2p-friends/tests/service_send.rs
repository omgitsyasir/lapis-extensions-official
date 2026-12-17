//! P5: `friend.send` against the fake network (delivery, queueing, topics, limits).

mod support;

use std::time::Duration;

use lapis_p2p_friends::channel::Role;
use lapis_p2p_friends::contract::send::SendParams;
use lapis_p2p_friends::contract::wrapper::to_base64;
use lapis_p2p_friends::contract::TransportState::{Delivered, Queued, Unreachable};
use lapis_p2p_friends::error::ErrorCode;
use support::rig::*;
use support::*;
use tokio::time::Instant;

use support::sends::*;

#[tokio::test(start_paused = true)]
async fn send_delivers_to_every_transport_and_reports_each_one() {
    let (rig, mut one, mut two) = two_friends().await;
    let result = rig
        .service
        .send(params(&[&rig.friend, &rig.friend2], b"hello", None))
        .await
        .unwrap();
    assert_eq!(states(&result), [Delivered, Delivered]);
    assert_eq!(result.results[0].transport, transport(&rig.friend));
    assert_eq!(result.results[1].transport, transport(&rig.friend2));
    assert_eq!(bodies(&mut one), [b"hello".to_vec()]);
    assert_eq!(bodies(&mut two), [b"hello".to_vec()]);
}

#[tokio::test(start_paused = true)]
async fn all_of_not_any_of_sends_to_every_transport_even_after_the_first_delivery() {
    let (rig, _one, mut two) = two_friends().await;
    let result = rig
        .service
        .send(params(&[&rig.friend, &rig.friend2], b"x", None))
        .await
        .unwrap();
    assert_eq!(states(&result), [Delivered, Delivered]);
    assert_eq!(rig.spy.sent().len(), 2);
    assert_eq!(bodies(&mut two).len(), 1);
}

#[tokio::test(start_paused = true)]
async fn send_to_an_offline_peer_without_ttl_is_unreachable_and_nothing_is_queued() {
    let (rig, _one, _two) = two_friends().await;
    rig.net.set_online(&rig.friend, false);
    let start = Instant::now();
    let result = rig
        .service
        .send(params(&[&rig.friend], b"x", None))
        .await
        .unwrap();
    assert_eq!(states(&result), [Unreachable]);
    assert_eq!(start.elapsed(), Duration::ZERO, "no wait for a connection");
    assert!(rig.me.pending().unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn send_to_an_offline_peer_with_ttl_is_queued_with_that_ttl() {
    let (rig, mut one, _two) = two_friends().await;
    rig.net.set_online(&rig.friend, false);
    let result = rig
        .service
        .send(params(&[&rig.friend], b"later", Some(100)))
        .await
        .unwrap();
    assert_eq!(states(&result), [Queued]);
    advance(99).await;
    assert_eq!(rig.me.pending().unwrap().len(), 1);
    advance(2).await;
    assert!(
        rig.me.pending().unwrap().is_empty(),
        "the ttl of the request ended it"
    );
    rig.net.set_online(&rig.friend, true);
    assert!(drain(&mut one)
        .iter()
        .all(|e| !matches!(e, lapis_p2p_friends::channel::ChannelEvent::Message(_))));
}

#[tokio::test(start_paused = true)]
async fn send_with_ttl_to_an_online_peer_is_delivered() {
    let (rig, mut one, _two) = two_friends().await;
    let result = rig
        .service
        .send(params(&[&rig.friend], b"now", Some(60)))
        .await
        .unwrap();
    assert_eq!(states(&result), [Delivered]);
    assert_eq!(bodies(&mut one), [b"now".to_vec()]);
}

#[tokio::test(start_paused = true)]
async fn ttl_zero_or_over_604800_is_a_bad_request() {
    let (rig, _one, _two) = two_friends().await;
    for ttl in [0, 604_801] {
        let err = rig
            .service
            .send(params(&[&rig.friend], b"x", Some(ttl)))
            .await
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::BadRequest, "ttl {ttl}");
    }
    assert!(rig.spy.sent().is_empty());
    let ok = rig
        .service
        .send(params(&[&rig.friend], b"x", Some(604_800)))
        .await
        .unwrap();
    assert_eq!(states(&ok), [Delivered]);
}

#[tokio::test(start_paused = true)]
async fn a_message_over_46_kib_is_too_large_and_never_sent() {
    let (rig, _one, _two) = two_friends().await;
    let err = rig
        .service
        .send(params(&[&rig.friend], &vec![7u8; 47_105], None))
        .await
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::TooLarge);
    assert!(rig.spy.sent().is_empty());
    let bad = SendParams {
        message: "!!not base64!!".into(),
        ..params(&[&rig.friend], b"x", None)
    };
    assert_eq!(
        rig.service.send(bad).await.unwrap_err().code,
        ErrorCode::BadRequest
    );
}

#[tokio::test(start_paused = true)]
async fn a_worst_case_46_kib_message_is_delivered_through_the_fake() {
    let (rig, mut one, _two) = two_friends().await;
    let bytes: Vec<u8> = (0..47_104u32).map(|n| (n % 251) as u8 | 0x80).collect();
    let result = rig
        .service
        .send(params(&[&rig.friend], &bytes, None))
        .await
        .unwrap();
    assert_eq!(states(&result), [Delivered]);
    assert_eq!(bodies(&mut one), [bytes]);
    // The unpadded spelling of the same bytes is accepted too.
    let unpadded = SendParams {
        message: to_base64(b"abcd!").trim_end_matches('=').to_owned(),
        ..params(&[&rig.friend], b"", None)
    };
    assert_eq!(
        states(&rig.service.send(unpadded).await.unwrap()),
        [Delivered]
    );
    assert_eq!(bodies(&mut one), [b"abcd!".to_vec()]);
}

#[tokio::test(start_paused = true)]
async fn a_restricted_friend_gets_the_friends_topic() {
    let (rig, _one, _two) = two_friends().await;
    rig.service
        .send(params(&[&rig.friend], b"x", None))
        .await
        .unwrap();
    assert_eq!(rig.spy.sent()[0].1, "lapis.friends");
}

#[tokio::test(start_paused = true)]
async fn a_full_peer_gets_the_own_topic() {
    let rig = Rig::started().await;
    let mut rx = rig.listen(&rig.own).await;
    let result = rig
        .service
        .send(params(&[&rig.own], b"mine", None))
        .await
        .unwrap();
    assert_eq!(states(&result), [Delivered]);
    assert_eq!(rig.spy.sent()[0].1, "lapis.friends.own");
    assert_eq!(messages(&drain(&mut rx))[0].topic, "lapis.friends.own");
}

#[tokio::test(start_paused = true)]
async fn an_admin_peer_gets_the_own_topic() {
    let rig = Rig::started().await;
    let _rx = rig.listen(&rig.own).await;
    rig.net.set_role(&rig.me, &rig.own, Role::admin());
    rig.service
        .send(params(&[&rig.own], b"x", None))
        .await
        .unwrap();
    assert_eq!(rig.spy.sent()[0].1, "lapis.friends.own");
}

#[tokio::test(start_paused = true)]
async fn the_role_is_looked_up_on_every_send() {
    let rig = Rig::started().await;
    let _rx = rig.listen(&rig.own).await;
    rig.service
        .send(params(&[&rig.own], b"x", None))
        .await
        .unwrap();
    rig.net.set_role(&rig.me, &rig.own, Role::restricted());
    rig.service
        .send(params(&[&rig.own], b"x", None))
        .await
        .unwrap();
    let topics: Vec<_> = rig.spy.sent().into_iter().map(|(_, t)| t).collect();
    assert_eq!(topics, ["lapis.friends.own", "lapis.friends"]);
}
