//! P5: `friend.pairStart` and `friend.pairAccept` against the fake network.

mod support;

use lapis_p2p_friends::channel::{AppChannel, Pairing, Role};
use lapis_p2p_friends::contract::pair::{PairAcceptParams, PairStartParams};
use lapis_p2p_friends::contract::TransportId;
use lapis_p2p_friends::error::ErrorCode;
use support::rig::*;
use support::*;

fn start(ttl: u64) -> PairStartParams {
    PairStartParams { ttl_seconds: ttl }
}

fn accept(text: &str) -> PairAcceptParams {
    PairAcceptParams {
        pairing: text.to_owned(),
    }
}

#[tokio::test(start_paused = true)]
async fn pair_start_returns_the_pairing_string_and_passes_the_ttl() {
    let rig = Rig::started().await;
    let result = rig.service.pair_start(start(600)).await.unwrap();
    // The fake's code lives for exactly the ttl: it works just before and not after.
    advance(599).await;
    assert!(rig.friend2.pair_accept(&result.pairing).await.is_ok());
    let again = rig.service.pair_start(start(10)).await.unwrap();
    advance(11).await;
    assert!(rig.friend.pair_accept(&again.pairing).await.is_err());
}

#[tokio::test(start_paused = true)]
async fn pair_start_ttl_bounds_are_enforced() {
    let rig = Rig::started().await;
    for ttl in [0, 604_801] {
        let err = rig.service.pair_start(start(ttl)).await.unwrap_err();
        assert_eq!(err.code, ErrorCode::BadRequest, "ttl {ttl}");
    }
    for ttl in [1, 604_800] {
        assert!(
            rig.service.pair_start(start(ttl)).await.is_ok(),
            "ttl {ttl}"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn pair_accept_returns_a_p2p_transport_with_the_inviters_device_id() {
    let rig = Rig::started().await;
    let code = rig.friend2.pair_start(600).await.unwrap();
    let result = rig.service.pair_accept(accept(&code)).await.unwrap();
    assert_eq!(result.transport, TransportId::p2p(rig.friend2.id()));
    assert_eq!(result.transport.kind, "p2p");
}

#[tokio::test(start_paused = true)]
async fn an_accepted_pairing_makes_the_peer_a_restricted_contact_on_the_friends_topic_only() {
    let rig = Rig::started().await;
    let code = rig.friend2.pair_start(600).await.unwrap();
    rig.service.pair_accept(accept(&code)).await.unwrap();
    let peers = rig.me.peers().await.unwrap();
    let paired = peers
        .iter()
        .find(|p| p.device_id == *rig.friend2.id())
        .unwrap();
    assert_eq!(paired.role, Role::restricted());
    let mut rx = rig.listen(&rig.friend2).await;
    let result = rig
        .service
        .send(params(&[&rig.friend2], b"hi", None))
        .await
        .unwrap();
    assert_eq!(
        result.results[0].state,
        lapis_p2p_friends::contract::TransportState::Delivered
    );
    assert_eq!(rig.spy.sent()[0].1, "lapis.friends");
    assert_eq!(messages(&drain(&mut rx))[0].topic, "lapis.friends");
}

#[tokio::test(start_paused = true)]
async fn a_wrong_or_used_pairing_is_pair_rejected() {
    let rig = Rig::started().await;
    let err = rig
        .service
        .pair_accept(accept("PAIR-9999"))
        .await
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::PairRejected);
    assert_eq!(err.data()["retryable"], false);
    let code = rig.friend2.pair_start(600).await.unwrap();
    rig.service.pair_accept(accept(&code)).await.unwrap();
    // The inviter is trusted now, which the daemon looks at first.
    let err = rig.service.pair_accept(accept(&code)).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::PairFailed);
    rig.net.remove_peer(&rig.me, &rig.friend2);
    let err = rig.service.pair_accept(accept(&code)).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::PairRejected);
    for bad in ["", "   ", &"x".repeat(2049)] {
        let err = rig.service.pair_accept(accept(bad)).await.unwrap_err();
        assert_eq!(err.code, ErrorCode::BadRequest);
    }
}

#[tokio::test(start_paused = true)]
async fn pairing_without_a_daemon_is_unavailable() {
    let rig = Rig::started().await;
    rig.net.drop_connection(&rig.me);
    let err = rig.service.pair_start(start(60)).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::Unavailable);
    assert_eq!(err.data()["retryable"], true);
    let err = rig
        .service
        .pair_accept(accept("PAIR-0001"))
        .await
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::Unavailable);
}
