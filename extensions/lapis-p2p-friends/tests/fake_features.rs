//! P2: the per-node feature flag and the connection of the sidecar to its daemon.

mod support;

use lapis_p2p_friends::channel::{AppChannel, ChannelError, ChannelEvent, Role, SendError};
use support::*;

#[tokio::test(start_paused = true)]
async fn app_messages_feature_is_reported_per_node() {
    let t = Trio::new();
    assert!(t.a.features().await.unwrap().app_messages);
    t.net.set_app_messages(&t.b, false);
    assert!(!t.b.features().await.unwrap().app_messages);
    assert!(t.a.features().await.unwrap().app_messages);
}

#[tokio::test(start_paused = true)]
async fn a_node_without_the_feature_refuses_topics_and_sends_with_missing() {
    let t = Trio::new();
    t.net.set_app_messages(&t.a, false);
    let err =
        t.a.set_topic(spec(TOPIC, &[Role::full()]))
            .await
            .unwrap_err();
    assert_eq!(err, ChannelError::Missing);
    assert_eq!(
        t.a.remove_topic(TOPIC).await.unwrap_err(),
        ChannelError::Missing
    );
    // Peer events still flow without the feature (a daemon that predates app messages).
    let mut rx = t.a.subscribe(&[]).await.unwrap();
    t.net.set_online(&t.b, false);
    assert_eq!(
        drain(&mut rx),
        [ChannelEvent::PeerOffline(t.b.id().clone())]
    );
    let err =
        t.a.send(t.b.id(), TOPIC, payload("x"), now())
            .await
            .unwrap_err();
    assert_eq!(err, SendError::Unavailable);
    // Identity and peers still work.
    assert_eq!(t.a.local_id().await.unwrap(), *t.a.id());
    assert_eq!(t.a.peers().await.unwrap().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn dropping_the_connection_emits_lost_and_fails_calls_with_unavailable() {
    let t = Trio::new();
    let mut rx = listen(&t.a, &[]).await;
    t.net.drop_connection(&t.a);
    assert_eq!(drain(&mut rx), [ChannelEvent::Lost]);
    assert!(rx.recv().await.is_none(), "the stream closes after Lost");
    assert_eq!(t.a.local_id().await.unwrap_err(), ChannelError::Unavailable);
    assert_eq!(t.a.peers().await.unwrap_err(), ChannelError::Unavailable);
    assert_eq!(t.a.features().await.unwrap_err(), ChannelError::Unavailable);
    let err =
        t.a.send(t.b.id(), TOPIC, payload("x"), now())
            .await
            .unwrap_err();
    assert_eq!(err, SendError::Unavailable);
}

#[tokio::test(start_paused = true)]
async fn peers_carry_the_features_the_peer_announced() {
    let t = Trio::new();
    assert_eq!(t.a.peers().await.unwrap()[0].features, ["app.messages"]);
    t.net.set_app_messages(&t.b, false);
    assert!(t.a.peers().await.unwrap()[0].features.is_empty());
}

#[tokio::test(start_paused = true)]
async fn an_offline_peer_reports_no_features() {
    let t = Trio::new();
    t.net.set_online(&t.b, false);
    let peers = t.a.peers().await.unwrap();
    assert!(!peers[0].online);
    assert!(peers[0].features.is_empty());
    t.net.set_online(&t.b, true);
    assert_eq!(t.a.peers().await.unwrap()[0].features, ["app.messages"]);
}

#[tokio::test(start_paused = true)]
async fn restoring_the_connection_allows_subscribing_again() {
    let t = Trio::new();
    t.net.drop_connection(&t.a);
    assert_eq!(
        t.a.subscribe(&[]).await.unwrap_err(),
        ChannelError::Unavailable
    );
    t.net.restore_connection(&t.a);
    let _rx = listen(&t.a, &[]).await;
    assert_eq!(t.a.local_id().await.unwrap(), *t.a.id());
}

#[tokio::test(start_paused = true)]
async fn a_daemon_restart_keeps_topics_and_queued_messages() {
    let t = Trio::new();
    t.b_listens().await;
    t.net.set_online(&t.b, false);
    let sent =
        t.a.send(t.b.id(), TOPIC, payload("x"), queued(None))
            .await
            .unwrap();
    t.net.restart(&t.b);
    assert_eq!(t.b.topics(), [spec(TOPIC, &[Role::restricted()])]);
    assert_eq!(t.a.pending().unwrap()[0].id, sent.id);
    // The restart ended the subscription; the topic is still registered.
    t.net.set_online(&t.b, true);
    let mut rx = listen(&t.b, &[TOPIC]).await;
    assert_eq!(messages(&drain(&mut rx))[0].id, sent.id);
}
