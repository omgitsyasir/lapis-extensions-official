//! `friend.send` scope: the topic follows the scope, and own content only reaches own devices.

mod support;

use lapis_p2p_friends::channel::Role;
use lapis_p2p_friends::contract::send::Scope;
use lapis_p2p_friends::contract::TransportId;
use lapis_p2p_friends::contract::TransportState::{Delivered, Unreachable};
use support::rig::*;
use support::sends::*;
use support::*;

const NOT_OWN: &str = "an own-scope message was not sent to a peer that is not an own device";

fn not_own_lines(rig: &Rig) -> usize {
    rig.log_lines()
        .iter()
        .filter(|l| l.contains(NOT_OWN))
        .count()
}

/// Sends `scope` to `to` and checks it arrived on `topic`, at the sender and the receiver.
async fn delivered_on(
    rig: &Rig,
    to: &lapis_p2p_friends::fake::FakeNode,
    scope: Scope,
    topic: &str,
) {
    let mut rx = rig.listen(to).await;
    let result = rig
        .service
        .send(params_scoped(&[to], b"x", None, scope))
        .await
        .unwrap();
    assert_eq!(states(&result), [Delivered]);
    assert_eq!(rig.spy.sent()[0].1, topic);
    assert_eq!(messages(&drain(&mut rx))[0].topic, topic);
}

#[tokio::test(start_paused = true)]
async fn friend_scope_uses_the_friends_topic_for_a_restricted_peer() {
    let rig = Rig::started().await;
    delivered_on(&rig, &rig.friend, Scope::Friend, "lapis.friends").await;
}

#[tokio::test(start_paused = true)]
async fn friend_scope_uses_the_friends_topic_for_a_full_peer() {
    let rig = Rig::started().await;
    delivered_on(&rig, &rig.own, Scope::Friend, "lapis.friends").await;
}

#[tokio::test(start_paused = true)]
async fn own_scope_uses_the_own_topic_for_a_full_peer() {
    let rig = Rig::started().await;
    delivered_on(&rig, &rig.own, Scope::Own, "lapis.friends.own").await;
}

#[tokio::test(start_paused = true)]
async fn own_scope_uses_the_own_topic_for_an_admin_peer() {
    let rig = Rig::started().await;
    rig.net.set_role(&rig.me, &rig.own, Role::admin());
    delivered_on(&rig, &rig.own, Scope::Own, "lapis.friends.own").await;
}

#[tokio::test(start_paused = true)]
async fn own_scope_to_a_restricted_peer_is_unreachable_and_nothing_is_sent() {
    let rig = Rig::started().await;
    let mut rx = rig.listen(&rig.friend).await;
    let result = rig
        .service
        .send(params_scoped(&[&rig.friend], b"mine", None, Scope::Own))
        .await
        .unwrap();
    assert_eq!(states(&result), [Unreachable]);
    assert!(messages(&drain(&mut rx)).is_empty());
    // Nor queued for later.
    rig.net.set_online(&rig.friend, false);
    let result = rig
        .service
        .send(params_scoped(&[&rig.friend], b"mine", Some(60), Scope::Own))
        .await
        .unwrap();
    assert_eq!(states(&result), [Unreachable]);
    assert!(rig.spy.sent().is_empty());
    assert!(rig.me.pending().unwrap().is_empty());
    assert_eq!(not_own_lines(&rig), 2, "one line per request");
}

#[tokio::test(start_paused = true)]
async fn own_scope_to_an_unknown_role_is_unreachable_and_nothing_is_sent() {
    let rig = Rig::started().await;
    let _rx = rig.listen(&rig.own).await;
    rig.net
        .set_role(&rig.me, &rig.own, Role::new("something-else"));
    let result = rig
        .service
        .send(params_scoped(&[&rig.own], b"x", None, Scope::Own))
        .await
        .unwrap();
    assert_eq!(states(&result), [Unreachable]);
    assert!(rig.spy.sent().is_empty());
    assert_eq!(not_own_lines(&rig), 1);
}

#[tokio::test(start_paused = true)]
async fn own_scope_mixed_transports_answer_each_in_order() {
    let (rig, mut one, mut two) = two_friends().await;
    let mut own = rig.listen(&rig.own).await;
    let mut p = params_scoped(
        &[&rig.friend, &rig.own, &rig.friend2, &rig.own],
        b"mine",
        None,
        Scope::Own,
    );
    p.transport_ids.push(TransportId {
        kind: "matrix".into(),
        id: "x".into(),
    });
    let result = rig.service.send(p).await.unwrap();
    assert_eq!(
        states(&result),
        [Unreachable, Delivered, Unreachable, Delivered, Unreachable]
    );
    assert_eq!(
        rig.spy.sent(),
        [(rig.own.id().clone(), "lapis.friends.own".to_owned())]
    );
    assert_eq!(bodies(&mut own), [b"mine".to_vec()]);
    assert!(bodies(&mut one).is_empty());
    assert!(bodies(&mut two).is_empty());
    assert_eq!(not_own_lines(&rig), 1, "two refused peers, one line");
}

#[tokio::test(start_paused = true)]
async fn a_role_lowered_from_full_to_restricted_applies_to_the_next_own_send() {
    let rig = Rig::started().await;
    delivered_on(&rig, &rig.own, Scope::Own, "lapis.friends.own").await;
    rig.net.set_role(&rig.me, &rig.own, Role::restricted());
    let result = rig
        .service
        .send(params_scoped(&[&rig.own], b"x", None, Scope::Own))
        .await
        .unwrap();
    assert_eq!(states(&result), [Unreachable]);
    assert_eq!(rig.spy.sent().len(), 1);
}
