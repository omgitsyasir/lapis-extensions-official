//! The request cap of the wire: 8 run at once, 64 more wait, the rest are refused with the
//! retryable `friends.busy`. Paused time only.

mod support;

use std::time::Duration;

use lapis_p2p_friends::wire::{MAX_IN_FLIGHT, MAX_WAITING};
use serde_json::Value;
use support::host::{send_params, HostSim};

/// A host whose friend never acks (a send to it stays pending) and a second, quick friend.
async fn host_with_a_slow_friend() -> (HostSim, support::Events, support::Events) {
    let mut host = HostSim::new();
    host.started().await;
    host.net.pair(&host.me, &host.friend2);
    let quiet = host.listen(&host.friend2).await;
    let slow = host.listen(&host.friend).await;
    host.net.set_never_acks(&host.friend, true);
    (host, quiet, slow)
}

fn answered(host: &HostSim, id: i64) -> Option<Value> {
    host.messages().into_iter().find(|m| m["id"] == id)
}

#[test]
fn the_caps_are_8_and_64() {
    assert_eq!((MAX_IN_FLIGHT, MAX_WAITING), (8, 64));
}

/// Fails when the cap is removed: the quick ninth request would be answered at once.
#[tokio::test(start_paused = true)]
async fn a_ninth_request_waits_until_one_of_the_eight_is_done() {
    let (mut host, _quiet, _slow) = host_with_a_slow_friend().await;
    let mut slow = Vec::new();
    for _ in 0..MAX_IN_FLIGHT {
        let p = send_params(&["FRIEND-0002"], "aGk=", None);
        slow.push(host.send_request("friend.send", p).await);
    }
    let p = send_params(&["FRIENDTWO-0003"], "aGk=", None);
    let ninth = host.send_request("friend.send", p).await;
    host.settle().await;
    tokio::time::advance(Duration::from_secs(5)).await;
    host.settle().await;
    assert!(
        answered(&host, ninth).is_none(),
        "the ninth ran while 8 were in flight"
    );
    host.response(ninth).await;
    assert!(slow.iter().all(|id| answered(&host, *id).is_some()));
}

#[tokio::test(start_paused = true)]
async fn requests_past_the_waiting_queue_are_refused_as_busy_and_the_rest_answered() {
    let (mut host, _quiet, _slow) = host_with_a_slow_friend().await;
    let admitted = MAX_IN_FLIGHT + MAX_WAITING;
    let mut ids = Vec::new();
    for _ in 0..admitted {
        let p = send_params(&["FRIEND-0002"], "aGk=", None);
        ids.push(host.send_request("friend.send", p).await);
    }
    let p = send_params(&["FRIENDTWO-0003"], "aGk=", None);
    let refused = host.send_request("friend.send", p).await;
    host.settle().await;
    let answer = answered(&host, refused).expect("refused at once, not queued");
    assert_eq!(answer["error"]["code"], -32000);
    assert_eq!(answer["error"]["data"]["code"], "friends.busy");
    assert_eq!(answer["error"]["data"]["retryable"], true);
    assert!(ids.iter().all(|id| answered(&host, *id).is_none()));
    // Every admitted request still gets exactly one answer, in waves of 8.
    for _ in 0..40 {
        if ids.iter().all(|id| answered(&host, *id).is_some()) {
            break;
        }
        tokio::time::advance(Duration::from_secs(30)).await;
        host.settle().await;
    }
    for id in &ids {
        let answer = answered(&host, *id).unwrap_or_else(|| panic!("no answer for {id}"));
        assert!(answer.get("result").is_some(), "{answer}");
    }
    // The queue has room again.
    let p = send_params(&["FRIENDTWO-0003"], "aGk=", None);
    let again = host.request("friend.send", p).await;
    assert!(again.get("result").is_some(), "{again}");
}
