//! The fake's removal by role and queue-on-removal behaviour.

mod support;

use lapis_p2p_friends::channel::{AppChannel, ChannelEvent, RemoveError, Role};
use support::*;

#[tokio::test(start_paused = true)]
async fn remove_restricted_peer_removes_only_a_restricted_peer() {
    let t = Trio::new();
    t.net.set_role(&t.a, &t.b, Role::full());
    assert_eq!(
        t.a.remove_restricted_peer(t.b.id()).await,
        Err(RemoveError::NotRestricted)
    );
    assert_eq!(
        t.a.remove_restricted_peer(t.c.id()).await,
        Err(RemoveError::NotFound)
    );
    assert_eq!(t.a.peers().await.unwrap().len(), 1);
    t.net.set_role(&t.a, &t.b, Role::restricted());
    assert_eq!(t.a.remove_restricted_peer(t.b.id()).await, Ok(()));
    assert!(t.a.peers().await.unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn removing_a_peer_drops_its_queue_and_reports_it_expired() {
    let t = Trio::new();
    let mut outbox = listen(&t.a, &[TOPIC]).await;
    t.net.set_online(&t.b, false);
    let sent =
        t.a.send(t.b.id(), TOPIC, payload("late"), queued(Some(120)))
            .await
            .unwrap();
    t.a.remove_restricted_peer(t.b.id()).await.unwrap();
    settle().await;
    assert!(t.a.pending().unwrap().is_empty());
    let expired: Vec<_> = drain(&mut outbox)
        .into_iter()
        .filter_map(|e| match e {
            ChannelEvent::Expired { id, reason, .. } => Some((id, reason)),
            _ => None,
        })
        .collect();
    assert_eq!(expired, [(sent.id, "peer removed".to_owned())]);
}

#[tokio::test(start_paused = true)]
async fn without_conditional_removal_nothing_is_removed() {
    let t = Trio::new();
    t.net.set_conditional_remove(&t.a, false);
    assert_eq!(
        t.a.remove_restricted_peer(t.b.id()).await,
        Err(RemoveError::Unsupported)
    );
    assert_eq!(t.a.peers().await.unwrap().len(), 1);
    t.net.set_conditional_remove(&t.a, true);
    assert_eq!(t.a.remove_restricted_peer(t.b.id()).await, Ok(()));
}
