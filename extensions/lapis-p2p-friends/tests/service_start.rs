//! P5: the start sequence, topic registration, transport ids and reconnect.

mod support;

use std::time::Duration;

use lapis_p2p_friends::channel::{PeerId, Role, TopicSpec};
use lapis_p2p_friends::contract::notify::TransportIdsParams;
use lapis_p2p_friends::contract::TransportId;
use lapis_p2p_friends::service::{AppMessages, Notification};
use support::rig::*;
use support::*;

fn ids_of(notes: &[Notification]) -> Vec<TransportIdsParams> {
    notes
        .iter()
        .filter_map(|n| match n {
            Notification::TransportIds(p) => Some(p.clone()),
            _ => None,
        })
        .collect()
}

fn sorted(mut specs: Vec<TopicSpec>) -> Vec<TopicSpec> {
    specs.iter_mut().for_each(|s| s.roles.sort());
    specs
}

#[tokio::test(start_paused = true)]
async fn startup_registers_both_topics_with_the_right_roles() {
    let rig = Rig::started().await;
    let roles = |names: &[&str]| names.iter().map(|n| Role::new(*n)).collect::<Vec<_>>();
    assert_eq!(
        sorted(rig.me.topics()),
        [
            spec("lapis.friends", &roles(&["admin", "full", "restricted"])),
            spec("lapis.friends.own", &roles(&["admin", "full"])),
        ]
    );
    assert_eq!(
        rig.spy.topic_names(),
        ["lapis.friends", "lapis.friends.own"]
    );
}

#[tokio::test(start_paused = true)]
async fn startup_without_app_messages_registers_nothing() {
    let mut rig = Rig::new();
    rig.net.set_app_messages(&rig.me, false);
    rig.service.start();
    settle().await;
    assert!(rig.spy.topic_names().is_empty());
    assert!(rig.me.topics().is_empty());
    assert_eq!(rig.service.status().app_messages, AppMessages::Missing);
    // The transport id is still announced: it needs no app messages.
    assert_eq!(ids_of(&rig.drain()).len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_topic_failure_is_retried_with_backoff_in_virtual_time() {
    let rig = Rig::new();
    rig.spy
        .fail_topics
        .store(3, std::sync::atomic::Ordering::SeqCst);
    rig.service.start();
    settle().await;
    advance(1).await;
    advance(2).await;
    advance(4).await;
    let times = rig.spy.topic_times();
    let first = times[0];
    let offsets: Vec<u64> = times
        .iter()
        .map(|t| t.duration_since(first).as_secs())
        .collect();
    // Failed at 0, 1 and 3 s (first topic each time), then both topics at 7 s.
    assert_eq!(offsets, [0, 1, 3, 7, 7]);
    assert_eq!(rig.me.topics().len(), 2);
    assert_eq!(rig.service.status().app_messages, AppMessages::Available);
    assert!(rig.service.status().problem.is_none());
}

#[tokio::test(start_paused = true)]
async fn startup_sends_transport_ids_with_the_local_device_id() {
    let mut rig = Rig::started().await;
    let ids = ids_of(&rig.drain());
    assert_eq!(
        ids,
        [TransportIdsParams {
            ids: vec![TransportId::p2p(rig.me.id())]
        }]
    );
}

#[tokio::test(start_paused = true)]
async fn transport_ids_are_not_resent_when_unchanged_after_a_reconnect() {
    let mut rig = Rig::started().await;
    assert_eq!(ids_of(&rig.drain()).len(), 1);
    rig.net.drop_connection(&rig.me);
    rig.net.restore_connection(&rig.me);
    settle().await; // the service sees the loss and starts its 1 s wait
    advance(2).await;
    assert!(rig.spy.topic_names().len() >= 4, "it reconnected");
    assert!(ids_of(&rig.drain()).is_empty());
}

#[tokio::test(start_paused = true)]
async fn transport_ids_change_when_the_daemon_identity_changes() {
    let mut rig = Rig::started().await;
    rig.drain();
    let new_id = PeerId::parse("NEWIDENTITY-0042").unwrap();
    *rig.spy.local_id.lock().unwrap() = Some(new_id.clone());
    rig.net.drop_connection(&rig.me);
    rig.net.restore_connection(&rig.me);
    settle().await;
    advance(2).await;
    assert_eq!(
        ids_of(&rig.drain()),
        [TransportIdsParams {
            ids: vec![TransportId::p2p(&new_id)]
        }]
    );
}

#[tokio::test(start_paused = true)]
async fn transport_ids_are_never_emptied_by_a_lost_connection() {
    let mut rig = Rig::started().await;
    rig.net.drop_connection(&rig.me);
    advance(10).await;
    rig.net.restore_connection(&rig.me);
    advance(40).await;
    let ids = ids_of(&rig.drain());
    assert_eq!(ids.len(), 1, "announced once, at the first start");
    assert!(ids.iter().all(|p| !p.ids.is_empty()));
}

#[tokio::test(start_paused = true)]
async fn a_lost_connection_reconnects_with_backoff_and_registers_the_topics_again() {
    let rig = Rig::started().await;
    assert_eq!(rig.spy.topic_names().len(), 2);
    let lost = tokio::time::Instant::now();
    rig.net.drop_connection(&rig.me);
    settle().await;
    advance(1).await; // first retry at 1 s: still down
    advance(1).await;
    rig.net.restore_connection(&rig.me); // at 2 s; the next try is at 3 s
    assert_eq!(rig.spy.topic_names().len(), 2, "not yet");
    advance(1).await;
    assert_eq!(rig.spy.topic_names().len(), 4, "registered again");
    let last = *rig.spy.topic_times().last().unwrap();
    assert_eq!(last.duration_since(lost), Duration::from_secs(3));
    // Running again: a message from a friend reaches the service.
    assert!(rig.me.pending().is_ok());
}

#[tokio::test(start_paused = true)]
async fn stop_leaves_both_topics_registered_and_senders_get_no_receiver() {
    // Superseded by lapis-p2p v0.2.0 A2: the topics stay; without a live subscription the
    // peer nacks `no receiver`, which is what tells the sender.
    let rig = Rig::started().await;
    rig.service.stop().await;
    assert_eq!(rig.me.topics().len(), 2, "topics are not removed");
    let err = rig
        .friend
        .send(rig.me.id(), "lapis.friends", payload("x"), now())
        .await
        .unwrap_err();
    assert_eq!(err.reason(), Some("no-receiver"));
}

use lapis_p2p_friends::channel::AppChannel;

#[tokio::test(start_paused = true)]
async fn the_backoff_between_attempts_is_capped_at_30_seconds() {
    let rig = Rig::new();
    rig.spy
        .fail_topics
        .store(100, std::sync::atomic::Ordering::SeqCst);
    rig.service.start();
    settle().await;
    // Attempts at 0, 1, 3, 7, 15, 31 s (waits 1, 2, 4, 8, 16), then every 30 s.
    for wait in [1, 2, 4, 8, 16, 30, 30, 30] {
        advance(wait).await;
    }
    let times = rig.spy.topic_times();
    let first = times[0];
    let offsets: Vec<u64> = times
        .iter()
        .map(|t| t.duration_since(first).as_secs())
        .collect();
    assert_eq!(offsets, [0, 1, 3, 7, 15, 31, 61, 91, 121]);
}
