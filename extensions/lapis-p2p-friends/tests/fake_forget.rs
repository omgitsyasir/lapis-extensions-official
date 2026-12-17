//! The fake's config versions, check-and-remove and queue-on-removal behaviour.

mod support;

use lapis_p2p_friends::channel::{AppChannel, ChannelEvent, RemoveError, Role};
use lapis_p2p_friends::fake::FakeNode;
use support::*;

async fn version(node: &FakeNode) -> String {
    node.role_snapshot().await.unwrap().version
}

#[tokio::test(start_paused = true)]
async fn every_peer_edit_changes_the_config_version() {
    let t = Trio::new();
    let mut seen = vec![version(&t.a).await];
    let form = |v: &str| v.len() == 16 && v.bytes().all(|b| b.is_ascii_hexdigit());
    assert!(form(&seen[0]));
    t.net.pair(&t.a, &t.c);
    seen.push(version(&t.a).await);
    t.net.set_role(&t.a, &t.c, Role::full());
    seen.push(version(&t.a).await);
    t.net.remove_peer(&t.a, &t.c);
    seen.push(version(&t.a).await);
    let current = seen.last().unwrap().clone();
    t.a.remove_peer_if(t.b.id(), &current).await.unwrap();
    seen.push(version(&t.a).await);
    t.net.unpair(&t.a, &t.b);
    seen.push(version(&t.a).await);
    assert!(seen.iter().all(|v| form(v)));
    let mut distinct = seen.clone();
    distinct.sort();
    distinct.dedup();
    assert_eq!(distinct.len(), seen.len(), "{seen:?}");
    // Looking changes nothing.
    assert_eq!(version(&t.a).await, version(&t.a).await);
}

#[tokio::test(start_paused = true)]
async fn remove_peer_if_refuses_a_stale_version() {
    let t = Trio::new();
    let old = version(&t.a).await;
    t.net.set_role(&t.a, &t.b, Role::full());
    assert_eq!(
        t.a.remove_peer_if(t.b.id(), &old).await,
        Err(RemoveError::Stale)
    );
    let snapshot = t.a.role_snapshot().await.unwrap();
    assert_eq!(snapshot.roles[t.b.id()], Role::full());
    assert_eq!(
        t.a.remove_peer_if(t.c.id(), &snapshot.version).await,
        Err(RemoveError::NotFound)
    );
    t.a.remove_peer_if(t.b.id(), &snapshot.version)
        .await
        .unwrap();
    assert!(t.a.role_snapshot().await.unwrap().roles.is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_queue_is_never_flushed_to_a_peer_the_sender_no_longer_trusts_and_expires_at_its_ttl() {
    let t = Trio::new();
    let mut inbox = t.b_listens().await;
    let mut outbox = listen(&t.a, &[TOPIC]).await;
    t.net.set_online(&t.b, false);
    let sent =
        t.a.send(t.b.id(), TOPIC, payload("late"), queued(Some(120)))
            .await
            .unwrap();
    // `a` forgets `b`; `b` still trusts `a` and would take the message.
    t.net.remove_peer(&t.a, &t.b);
    t.net.set_online(&t.b, true);
    settle().await;
    advance(60).await;
    assert!(messages(&drain(&mut inbox)).is_empty());
    assert_eq!(t.a.pending().unwrap().len(), 1);
    advance(60).await;
    assert!(t.a.pending().unwrap().is_empty());
    let expired: Vec<_> = drain(&mut outbox)
        .into_iter()
        .filter_map(|e| match e {
            ChannelEvent::Expired { id, reason, .. } => Some((id, reason)),
            _ => None,
        })
        .collect();
    assert_eq!(expired, [(sent.id, "ttl".to_owned())]);
    assert!(messages(&drain(&mut inbox)).is_empty());
}

#[tokio::test(start_paused = true)]
async fn without_cas_the_role_snapshot_is_unsupported() {
    let t = Trio::new();
    let current = version(&t.a).await;
    t.net.set_config_cas(&t.a, false);
    assert_eq!(
        t.a.role_snapshot().await.unwrap_err(),
        RemoveError::Unsupported
    );
    assert_eq!(
        t.a.remove_peer_if(t.b.id(), &current).await,
        Err(RemoveError::Unsupported)
    );
    t.net.set_config_cas(&t.a, true);
    assert!(t
        .a
        .role_snapshot()
        .await
        .unwrap()
        .roles
        .contains_key(t.b.id()));
}

#[tokio::test(start_paused = true)]
async fn cancel_queued_of_an_unknown_id_is_ok() {
    let t = Trio::new();
    t.net.set_online(&t.b, false);
    let sent =
        t.a.send(t.b.id(), TOPIC, payload("x"), queued(Some(120)))
            .await
            .unwrap();
    assert_eq!(t.a.cancel_queued("nothing").await, Ok(()));
    assert_eq!(t.a.queued_ids(t.b.id()).await.unwrap(), [sent.id.as_str()]);
    assert_eq!(t.a.cancel_queued(&sent.id).await, Ok(()));
    assert!(t.a.queued_ids(t.b.id()).await.unwrap().is_empty());
    // Gone already: still fine.
    assert_eq!(t.a.cancel_queued(&sent.id).await, Ok(()));
}
