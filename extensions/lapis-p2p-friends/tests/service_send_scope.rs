//! `friend.send` scope: `friend` is sent on the friends topic, `own` is never sent.

mod support;

use lapis_p2p_friends::contract::send::Scope;
use lapis_p2p_friends::contract::TransportId;
use lapis_p2p_friends::contract::TransportState::{Delivered, Unreachable};
use support::rig::*;
use support::sends::*;
use support::*;

#[tokio::test(start_paused = true)]
async fn friend_scope_uses_the_friends_topic_for_any_role() {
    let rig = Rig::started().await;
    for node in [&rig.friend, &rig.own] {
        let mut rx = rig.listen(node).await;
        let result = rig.service.send(params(&[node], b"x", None)).await.unwrap();
        assert_eq!(states(&result), [Delivered]);
        assert_eq!(messages(&drain(&mut rx))[0].topic, "lapis.friends");
    }
}

#[tokio::test(start_paused = true)]
async fn own_scope_is_unreachable_for_every_transport_and_nothing_is_sent() {
    let rig = Rig::started().await;
    let mut friend = rig.listen(&rig.friend).await;
    let mut own = rig.listen(&rig.own).await;
    for ttl in [None, Some(60)] {
        let mut p = params_scoped(&[&rig.friend, &rig.own], b"mine", ttl, Scope::Own);
        p.transport_ids.push(TransportId {
            kind: "matrix".into(),
            id: "x".into(),
        });
        let result = rig.service.send(p).await.unwrap();
        assert_eq!(states(&result), [Unreachable; 3]);
    }
    assert!(rig.spy.sent().is_empty());
    assert!(rig.me.pending().unwrap().is_empty());
    assert!(bodies(&mut friend).is_empty());
    assert!(bodies(&mut own).is_empty());
}
