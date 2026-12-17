//! A daemon that is not usable: the log lines across reconnects.

mod support;

use lapis_p2p_friends::channel::ChannelError;
use support::rig::*;
use support::*;

const DOWN: &str = "the lapis-p2p daemon is not usable";
const BACK: &str = "the lapis-p2p daemon is usable again";

fn lines(rig: &Rig, text: &str) -> usize {
    rig.log_lines().iter().filter(|l| l.contains(text)).count()
}

/// Advances second by second; returns the seconds at which the daemon line was written.
async fn logged_at(rig: &Rig, seconds: u64) -> Vec<u64> {
    let mut times = Vec::new();
    for second in 1..=seconds {
        let before = lines(rig, DOWN);
        advance(1).await;
        let new = lines(rig, DOWN) - before;
        times.extend(std::iter::repeat_n(second, new));
    }
    times
}

#[tokio::test(start_paused = true)]
async fn a_daemon_that_is_not_running_logs_once_then_at_most_once_a_minute() {
    let rig = Rig::new();
    rig.net.drop_connection(&rig.me);
    rig.service.start();
    settle().await;
    assert_eq!(lines(&rig, DOWN), 1);
    // Attempts at 1, 3, 7, 15, 31, 61, 91, 121, 151 and 181 s.
    assert_eq!(logged_at(&rig, 200).await, [61, 121, 181]);
    assert_eq!(lines(&rig, BACK), 0);
}

#[tokio::test(start_paused = true)]
async fn a_daemon_that_comes_back_logs_recovery_once_and_a_later_outage_logs_at_once() {
    let rig = Rig::new();
    rig.net.drop_connection(&rig.me);
    rig.service.start();
    settle().await;
    assert_eq!(lines(&rig, DOWN), 1);

    // Subscribed, but the peers cannot be read: not a recovery.
    *rig.spy.peers_error.lock().unwrap() = Some(ChannelError::Unavailable);
    rig.net.restore_connection(&rig.me);
    assert_eq!(logged_at(&rig, 10).await, [0u64; 0]);
    assert!(!rig.spy.topic_names().is_empty(), "it got that far");
    assert_eq!(lines(&rig, BACK), 0);

    *rig.spy.peers_error.lock().unwrap() = None;
    assert_eq!(logged_at(&rig, 100).await, [0u64; 0]);
    assert_eq!(lines(&rig, BACK), 1);

    // The first reconnect is 1 s after the loss, well within a minute of the recovery.
    rig.net.drop_connection(&rig.me);
    settle().await;
    assert_eq!(logged_at(&rig, 2).await, [1]);
    rig.net.restore_connection(&rig.me);
    logged_at(&rig, 40).await;
    assert_eq!(lines(&rig, BACK), 2);
}
