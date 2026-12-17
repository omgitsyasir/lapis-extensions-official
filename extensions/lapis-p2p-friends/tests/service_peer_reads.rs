//! A peer list that keeps failing: the retry backoff and the log lines.

mod support;

use std::sync::atomic::Ordering;

use lapis_p2p_friends::channel::{ChannelError, ChannelEvent};
use support::rig::*;
use support::*;

const FAILED: &str = "could not read the peers";
const RECOVERED: &str = "the peers can be read again";

fn set_failing(rig: &Rig, failing: bool) {
    let error = ChannelError::Failed {
        code: -32000,
        message: "refused".to_owned(),
    };
    *rig.spy.peers_error.lock().unwrap() = failing.then_some(error);
}

/// A daemon event that makes the service read the peer list.
async fn poke(rig: &Rig) {
    rig.spy.inject(ChannelEvent::PeersChanged);
    settle().await;
}

fn calls(rig: &Rig) -> usize {
    rig.spy.peers_calls.load(Ordering::SeqCst)
}

fn lines(rig: &Rig, text: &str) -> usize {
    rig.log_lines().iter().filter(|l| l.contains(text)).count()
}

async fn started() -> Rig {
    let rig = Rig::new();
    rig.spy.merge_events();
    rig.service.start();
    settle().await;
    rig
}

/// The first failed read has just happened.
async fn failing() -> Rig {
    let rig = started().await;
    set_failing(&rig, true);
    poke(&rig).await;
    rig
}

/// The seconds (from now) at which the peer list is read.
async fn read_times(rig: &Rig, seconds: u64) -> Vec<u64> {
    let mut times = Vec::new();
    for second in 1..=seconds {
        let before = calls(rig);
        advance(1).await;
        let new = calls(rig) - before;
        times.extend(std::iter::repeat_n(second, new));
    }
    times
}

#[tokio::test(start_paused = true)]
async fn a_failing_peer_list_read_backs_off_exponentially_up_to_60_seconds() {
    let rig = failing().await;
    assert_eq!(read_times(&rig, 40).await, [1, 3, 7, 15, 31]);
    // A read asked for by an event does not move the schedule.
    poke(&rig).await;
    assert_eq!(read_times(&rig, 210).await, [23, 83, 143, 203]);
}

#[tokio::test(start_paused = true)]
async fn a_failing_peer_list_logs_the_first_failure_then_at_most_once_a_minute() {
    let rig = failing().await;
    let mut logged = vec![0];
    for second in 1..=200u64 {
        let before = lines(&rig, FAILED);
        advance(1).await;
        if second % 5 == 0 {
            poke(&rig).await;
        }
        if lines(&rig, FAILED) > before {
            logged.push(second);
        }
    }
    assert_eq!(logged, [0, 60, 120, 180]);
    assert_eq!(lines(&rig, FAILED), 4);
}

#[tokio::test(start_paused = true)]
async fn a_recovered_peer_list_logs_recovery_once_and_the_backoff_starts_over() {
    let rig = failing().await;
    assert_eq!(read_times(&rig, 7).await, [1, 3, 7]);
    set_failing(&rig, false);
    assert_eq!(read_times(&rig, 100).await, [8]);
    poke(&rig).await;
    assert_eq!(lines(&rig, RECOVERED), 1);
    set_failing(&rig, true);
    poke(&rig).await;
    assert_eq!(lines(&rig, FAILED), 2);
    assert_eq!(read_times(&rig, 7).await, [1, 3, 7]);
}

#[tokio::test(start_paused = true)]
async fn a_full_host_queue_is_still_resent_after_a_second_while_the_peer_list_is_backing_off() {
    let mut rig = Rig::with_queue(1);
    rig.spy.merge_events();
    rig.service.start();
    settle().await;
    for _ in 0..10 {
        rig.drain();
        advance(1).await;
    }
    set_failing(&rig, true);
    poke(&rig).await;
    // The next retry is 32 s after the one at 31 s.
    read_times(&rig, 32).await;
    // Two offline reports, room for one.
    rig.net.set_online(&rig.friend, false);
    rig.net.set_online(&rig.own, false);
    settle().await;
    assert_eq!(Rig::seen(&rig.drain()).len(), 1);
    set_failing(&rig, false);
    assert_eq!(read_times(&rig, 3).await, [1]);
    assert_eq!(Rig::seen(&rig.drain()).len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_peer_list_that_stays_unavailable_across_reconnects_logs_once_a_minute_and_recovery_once()
{
    let rig = started().await;
    let before = rig.log_lines().len();
    let written = || rig.log_lines().split_off(before);
    let reads = calls(&rig);
    *rig.spy.peers_error.lock().unwrap() = Some(ChannelError::Unavailable);
    poke(&rig).await;
    // Reads at 0 s and at each reconnect (1, 3, 7, 15, 31, 61, 91, 121, 151, 181 s).
    for _ in 0..200 {
        advance(1).await;
    }
    assert_eq!(calls(&rig) - reads, 11);
    let outage = written();
    assert_eq!(outage.len(), 4, "{outage:?}");
    assert!(outage.iter().all(|l| l.contains(FAILED)), "{outage:?}");
    set_failing(&rig, false);
    for _ in 0..100 {
        advance(1).await;
    }
    let all = written();
    assert_eq!(all.len(), 5, "{all:?}");
    assert!(all[4].contains(RECOVERED), "{all:?}");
}
