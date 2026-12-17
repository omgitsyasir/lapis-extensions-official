//! A stream of events that never pauses starves neither the rechecks, the retries nor the
//! state re-send.

mod support;

use lapis_p2p_friends::channel::{AppChannel, ChannelEvent, RemoveError, Role};
use lapis_p2p_friends::service::Notification;
use support::rig::*;
use support::spy::Spy;
use support::*;
use tokio::task::JoinHandle;

/// More than the service handles before it is made to yield, so its event queue never runs
/// empty.
const PER_TURN: usize = 256;
/// How many turns a test waits for what it expects.
const TURNS: usize = 2000;

fn producer(spy: &Spy) -> JoinHandle<()> {
    let spy = spy.clone();
    tokio::spawn(async move {
        loop {
            for _ in 0..PER_TURN {
                spy.inject(ChannelEvent::PeerOnline(pid("STRANGER-0009")));
            }
            tokio::task::yield_now().await;
        }
    })
}

/// A started rig whose events can be injected.
async fn merged(options: Options) -> Rig {
    let rig = Rig::with(options);
    rig.spy.merge_events();
    rig.service.start();
    settle().await;
    rig
}

async fn friend_is_gone(rig: &Rig) -> bool {
    let peers = rig.me.peers().await.unwrap();
    peers.iter().all(|p| &p.device_id != rig.friend.id())
}

/// Whether the friend is removed within a bounded number of turns.
async fn removed_under_load(rig: &Rig) -> bool {
    for _ in 0..TURNS {
        tokio::task::yield_now().await;
        if friend_is_gone(rig).await {
            return true;
        }
    }
    false
}

#[tokio::test(start_paused = true)]
async fn a_constant_event_stream_does_not_starve_the_recheck() {
    let rig = merged(Options::default()).await;
    rig.net.set_online(&rig.friend, false);
    rig.service
        .send(params(&[&rig.friend], b"bye", Some(3600)))
        .await
        .unwrap();
    let held = rig
        .service
        .forget_peer(forget_remove(&rig.friend))
        .await
        .unwrap();
    assert!(held.deferred);
    // A cancel sends no event: only the recheck notices.
    for id in rig.me.queued_ids(rig.friend.id()).await.unwrap() {
        rig.me.cancel(&id).unwrap();
    }
    settle().await;
    let load = producer(&rig.spy);
    tokio::time::advance(std::time::Duration::from_secs(61)).await;
    let removed = removed_under_load(&rig).await;
    load.abort();
    assert!(removed);
}

#[tokio::test(start_paused = true)]
async fn a_constant_event_stream_does_not_starve_a_retry() {
    let rig = merged(Options::default()).await;
    *rig.spy.remove_error.lock().unwrap() = Some(RemoveError::Unavailable);
    assert!(rig
        .service
        .forget_peer(forget_remove(&rig.friend))
        .await
        .is_err());
    *rig.spy.remove_error.lock().unwrap() = None;
    settle().await;
    let load = producer(&rig.spy);
    tokio::time::advance(std::time::Duration::from_secs(6)).await;
    let removed = removed_under_load(&rig).await;
    load.abort();
    assert!(removed);
}

#[tokio::test(start_paused = true)]
async fn a_constant_event_stream_does_not_starve_the_state_resend() {
    // Room for one notification: the status finds the queue full.
    let mut rig = merged(Options {
        queue: 1,
        ..Options::default()
    })
    .await;
    let load = producer(&rig.spy);
    let first = rig.drain();
    assert!(
        matches!(first[..], [Notification::TransportIds(_)]),
        "{first:?}"
    );
    tokio::time::advance(std::time::Duration::from_secs(2)).await;
    let mut resent = false;
    for _ in 0..TURNS {
        tokio::task::yield_now().await;
        let notes = rig.drain();
        if notes
            .iter()
            .any(|n| matches!(n, Notification::StatusChanged(_)))
        {
            resent = true;
            break;
        }
    }
    load.abort();
    assert!(resent);
    assert_eq!(rig.me.peers().await.unwrap()[0].role, Role::restricted());
}
