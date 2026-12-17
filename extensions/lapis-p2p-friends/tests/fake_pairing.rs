//! P2: pairing with single-use codes in virtual time.

mod support;

use std::time::Duration;

use lapis_p2p_friends::channel::{AppChannel, PairError, Pairing, Role};
use lapis_p2p_friends::fake::FakeNet;
use support::Trio;

#[tokio::test(start_paused = true)]
async fn pair_start_gives_a_code_and_accept_pairs_both_sides_as_restricted() {
    let net = FakeNet::new();
    let a = net.add_node("AAAA-0001");
    let b = net.add_node("BBBB-0002");
    let code = a.pair_start(600).await.unwrap();
    assert!(!code.is_empty());
    b.pair_accept(&code).await.unwrap();
    let from_a = a.peers().await.unwrap();
    let from_b = b.peers().await.unwrap();
    assert_eq!((from_a.len(), from_b.len()), (1, 1));
    assert_eq!(from_a[0].role, Role::restricted());
    assert_eq!(from_b[0].role, Role::restricted());
    assert_eq!(from_a[0].device_id, *b.id());
    assert!(from_a[0].online);
}

#[tokio::test(start_paused = true)]
async fn pair_accept_returns_the_inviters_device_id() {
    let net = FakeNet::new();
    let a = net.add_node("AAAA-0001");
    let b = net.add_node("BBBB-0002");
    let code = a.pair_start(60).await.unwrap();
    assert_eq!(b.pair_accept(&code).await.unwrap(), *a.id());
}

#[tokio::test(start_paused = true)]
async fn a_wrong_code_is_rejected_with_minus_32004() {
    let net = FakeNet::new();
    let a = net.add_node("AAAA-0001");
    let b = net.add_node("BBBB-0002");
    let _ = a.pair_start(60).await.unwrap();
    assert_eq!(
        b.pair_accept("nope").await.unwrap_err(),
        PairError::Rejected
    );
    assert_eq!(lapis_p2p_friends::channel::PAIR_WRONG_CODE, -32004);
    assert!(b.peers().await.unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_code_is_single_use() {
    let net = FakeNet::new();
    let a = net.add_node("AAAA-0001");
    let b = net.add_node("BBBB-0002");
    let c = net.add_node("CCCC-0003");
    let code = a.pair_start(60).await.unwrap();
    b.pair_accept(&code).await.unwrap();
    assert_eq!(c.pair_accept(&code).await.unwrap_err(), PairError::Rejected);
}

#[tokio::test(start_paused = true)]
async fn a_code_expires_after_its_ttl_in_virtual_time() {
    let net = FakeNet::new();
    let a = net.add_node("AAAA-0001");
    let b = net.add_node("BBBB-0002");
    let code = a.pair_start(60).await.unwrap();
    tokio::time::advance(Duration::from_secs(59)).await;
    let still = a.pair_start(60).await.unwrap();
    assert_ne!(still, code);
    tokio::time::advance(Duration::from_secs(1)).await;
    assert_eq!(b.pair_accept(&code).await.unwrap_err(), PairError::Rejected);
    assert!(b.pair_accept(&still).await.is_ok());
    assert!(matches!(a.pair_start(0).await, Err(PairError::Failed(_))));
}

#[tokio::test(start_paused = true)]
async fn open_pairings_do_not_survive_a_daemon_restart() {
    let net = FakeNet::new();
    let a = net.add_node("AAAA-0001");
    let b = net.add_node("BBBB-0002");
    let code = a.pair_start(600).await.unwrap();
    net.restart(&a);
    assert_eq!(b.pair_accept(&code).await.unwrap_err(), PairError::Rejected);
    let fresh = a.pair_start(600).await.unwrap();
    b.pair_accept(&fresh).await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_still_trusted_device_is_not_paired_again_and_the_invite_stays_usable() {
    let t = Trio::new();
    let code = t.a.pair_start(600).await.unwrap();
    let refused = t.b.pair_accept(&code).await.unwrap_err();
    assert!(matches!(refused, PairError::Failed(_)), "{refused:?}");
    t.net.remove_peer(&t.b, &t.a);
    assert_eq!(t.b.pair_accept(&code).await.unwrap(), *t.a.id());
}
