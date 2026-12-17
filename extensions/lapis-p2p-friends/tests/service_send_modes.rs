//! `friend.send` timing and mode: all transports at once, and what mode reaches the channel.

mod support;

use std::time::Duration;

use lapis_p2p_friends::channel::SendMode;
use lapis_p2p_friends::contract::TransportState;
use support::rig::*;
use support::sends::*;
use tokio::time::Instant;

#[tokio::test(start_paused = true)]
async fn transports_run_in_parallel_not_one_after_the_other() {
    let (rig, _one, _two) = two_friends().await;
    *rig.spy.send_delay.lock().unwrap() = Some(Duration::from_secs(30));
    let started = Instant::now();
    let result = rig
        .service
        .send(params(&[&rig.friend, &rig.friend2], b"hello", None))
        .await
        .unwrap();
    let took = started.elapsed();
    assert_eq!(
        states(&result),
        [TransportState::Delivered, TransportState::Delivered]
    );
    assert!(
        took >= Duration::from_secs(30) && took < Duration::from_secs(40),
        "two 30 s transports took {took:?}, not 60 s"
    );
}

#[tokio::test(start_paused = true)]
async fn a_send_without_ttl_is_direct_and_never_waits_for_a_connection() {
    let (rig, _one, _two) = two_friends().await;
    rig.service
        .send(params(&[&rig.friend], b"x", None))
        .await
        .unwrap();
    let modes = rig.spy.modes.lock().unwrap().clone();
    assert_eq!(
        modes,
        [SendMode {
            queue: false,
            ttl_seconds: None,
            connect_timeout_seconds: Some(0),
        }]
    );
}

#[tokio::test(start_paused = true)]
async fn a_send_with_ttl_queues_with_that_ttl_and_never_waits_for_a_connection() {
    let (rig, _one, _two) = two_friends().await;
    rig.service
        .send(params(&[&rig.friend, &rig.friend2], b"x", Some(3600)))
        .await
        .unwrap();
    let modes = rig.spy.modes.lock().unwrap().clone();
    assert_eq!(modes.len(), 2);
    for mode in modes {
        assert_eq!(
            mode,
            SendMode {
                queue: true,
                ttl_seconds: Some(3600),
                connect_timeout_seconds: Some(0),
            }
        );
    }
}
