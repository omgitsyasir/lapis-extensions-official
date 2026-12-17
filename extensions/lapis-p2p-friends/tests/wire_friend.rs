//! P7: the friend.* requests over the wire.

mod support;

use std::time::Duration;

use lapis_p2p_friends::channel::Pairing;
use lapis_p2p_friends::contract::names::{ALL_METHODS, ALL_NOTIFICATIONS_OUT};
use lapis_p2p_friends::contract::wrapper::{decode, to_base64};
use lapis_p2p_friends::wire::{METHODS, NOTIFICATIONS_IN};
use serde_json::{json, Value};
use support::host::{send_params, HostSim};
use support::{drain, messages};

fn states(answer: &Value) -> Vec<String> {
    answer["result"]["results"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["state"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test(start_paused = true)]
async fn friend_send_returns_a_result_for_every_transport() {
    let mut host = HostSim::new();
    host.started().await;
    let mut inbox = host.listen(&host.friend).await;
    let mut params = send_params(
        &["FRIEND-0002", "FRIENDTWO-0003", "FRIEND-0002"],
        &to_base64(b"hello"),
        None,
    );
    params["transportIds"]
        .as_array_mut()
        .unwrap()
        .push(json!({"kind": "other", "id": "x"}));
    let answer = host.request("friend.send", params).await;
    assert_eq!(
        states(&answer),
        ["delivered", "unreachable", "delivered", "unreachable"]
    );
    let first = &answer["result"]["results"][0];
    assert_eq!(
        first["transport"],
        json!({"kind": "p2p", "id": "FRIEND-0002"})
    );
    let got = messages(&drain(&mut inbox));
    assert_eq!(got.len(), 1, "a transport named twice is sent once");
    assert_eq!(decode(&got[0].data).unwrap(), b"hello");
}

#[tokio::test(start_paused = true)]
async fn friend_send_with_bad_params_is_minus_32602_with_a_data_code() {
    let mut host = HostSim::new();
    host.started().await;
    for params in [
        json!({}),
        json!(null),
        json!({"transportIds": "no", "message": "aGk=", "scope": "friend"}),
        json!({"transportIds": [], "message": 7, "scope": "friend"}),
        send_params(&["FRIEND-0002"], "aGk=", Some(0)),
        send_params(&["FRIEND-0002"], "aGk=", Some(604_801)),
        json!({"transportIds": [{"kind": "P2P", "id": "x"}], "message": "aGk=", "scope": "friend"}),
    ] {
        let answer = host.request("friend.send", params.clone()).await;
        assert_eq!(answer["error"]["code"], -32602, "{params}");
        assert_eq!(answer["error"]["data"]["code"], "friends.bad-request");
        assert_eq!(answer["error"]["data"]["retryable"], false);
    }
}

#[tokio::test(start_paused = true)]
async fn send_without_scope_is_32602_bad_request_and_nothing_is_sent() {
    let mut host = HostSim::new();
    host.started().await;
    let mut inbox = host.listen(&host.friend).await;
    let mut params = send_params(&["FRIEND-0002"], "aGk=", Some(60));
    params.as_object_mut().unwrap().remove("scope");
    let answer = host.request("friend.send", params).await;
    assert_eq!(answer["error"]["code"], -32602);
    assert_eq!(answer["error"]["data"]["code"], "friends.bad-request");
    assert_eq!(answer["error"]["data"]["retryable"], false);
    assert!(host.spy.sent().is_empty(), "nothing was sent");
    assert!(host.me.pending().unwrap().is_empty(), "nothing was queued");
    assert!(messages(&drain(&mut inbox)).is_empty());
}

#[tokio::test(start_paused = true)]
async fn send_with_an_unknown_scope_is_32602_bad_request() {
    let mut host = HostSim::new();
    host.started().await;
    let mut inbox = host.listen(&host.friend).await;
    for scope in [
        json!("friends"),
        json!("Own"),
        json!(""),
        json!(null),
        json!(1),
    ] {
        let mut params = send_params(&["FRIEND-0002"], "aGk=", None);
        params["scope"] = scope.clone();
        let answer = host.request("friend.send", params).await;
        assert_eq!(answer["error"]["code"], -32602, "{scope}");
        assert_eq!(answer["error"]["data"]["code"], "friends.bad-request");
    }
    assert!(host.spy.sent().is_empty(), "nothing was sent");
    assert!(messages(&drain(&mut inbox)).is_empty());
}

#[tokio::test(start_paused = true)]
async fn friend_send_over_46_kib_is_a_too_large_error() {
    let mut host = HostSim::new();
    host.started().await;
    let mut inbox = host.listen(&host.friend).await;
    let over = to_base64(&vec![7u8; 47_105]);
    let answer = host
        .request("friend.send", send_params(&["FRIEND-0002"], &over, None))
        .await;
    assert_eq!(answer["error"]["code"], -32000);
    assert_eq!(answer["error"]["data"]["code"], "friends.too-large");
    assert_eq!(answer["error"]["data"]["retryable"], false);
    assert!(messages(&drain(&mut inbox)).is_empty(), "nothing was sent");
    // Exactly 46 KiB passes, padded or not.
    let exact = to_base64(&vec![7u8; 47_104]);
    let unpadded = exact.trim_end_matches('=').to_owned();
    for text in [exact, unpadded] {
        let answer = host
            .request("friend.send", send_params(&["FRIEND-0002"], &text, None))
            .await;
        assert_eq!(states(&answer), ["delivered"]);
    }
}

#[tokio::test(start_paused = true)]
async fn friend_send_with_bad_base64_is_a_bad_request() {
    let mut host = HostSim::new();
    host.started().await;
    for text in ["***", "aGk", "a-_b", "====", "aGk=aGk="] {
        let answer = host
            .request("friend.send", send_params(&["FRIEND-0002"], text, None))
            .await;
        let code = answer["error"]["code"].as_i64();
        // "aGk" is valid unpadded base64; everything else here is not.
        if text == "aGk" {
            assert!(answer.get("result").is_some());
        } else {
            assert_eq!(code, Some(-32602), "{text}");
            assert_eq!(answer["error"]["data"]["code"], "friends.bad-request");
        }
    }
}

#[tokio::test(start_paused = true)]
async fn eight_requests_in_flight_are_answered_in_any_order() {
    let mut host = HostSim::new();
    host.started().await;
    host.net.pair(&host.me, &host.friend2);
    let _quiet = host.listen(&host.friend2).await;
    // A connected peer that never acks: its sends take 10 virtual seconds.
    let _slow = host.listen(&host.friend).await;
    host.net.set_never_acks(&host.friend, true);
    let mut slow_ids = Vec::new();
    let mut fast_ids = Vec::new();
    for n in 0..9 {
        let slow = n % 2 == 0;
        let to = if slow {
            "FRIEND-0002"
        } else {
            "FRIENDTWO-0003"
        };
        let id = host
            .send_request("friend.send", send_params(&[to], "aGk=", None))
            .await;
        if slow {
            slow_ids.push(id)
        } else {
            fast_ids.push(id)
        }
    }
    let last = *slow_ids.last().unwrap();
    host.response(last).await;
    let order: Vec<i64> = host
        .messages()
        .iter()
        .filter_map(|m| m["id"].as_i64())
        .filter(|id| *id != 1)
        .collect();
    assert_eq!(order.len(), 9, "every request got exactly one answer");
    let position = |id: &i64| order.iter().position(|o| o == id).unwrap();
    let first_slow = slow_ids.iter().map(position).min().unwrap();
    let last_fast = fast_ids.iter().map(position).max().unwrap();
    assert!(
        last_fast < first_slow,
        "the fast ones overtook the slow ones: {order:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn cancel_drops_the_answer_of_a_pending_send() {
    let mut host = HostSim::new();
    host.started().await;
    let _slow = host.listen(&host.friend).await;
    host.net.set_never_acks(&host.friend, true);
    let id = host
        .send_request("friend.send", send_params(&["FRIEND-0002"], "aGk=", None))
        .await;
    host.settle().await;
    host.notify("$/cancel", json!({"id": id})).await;
    tokio::time::sleep(Duration::from_secs(120)).await;
    let status = host.request("status", json!({})).await;
    assert!(status.get("result").is_some());
    assert!(
        host.messages().iter().all(|m| m["id"] != id),
        "no answer to a cancelled request"
    );
}

#[tokio::test(start_paused = true)]
async fn pair_start_and_pair_accept_round_trip_over_the_wire() {
    let mut host = HostSim::new();
    host.started().await;
    let started = host
        .request("friend.pairStart", json!({"ttlSeconds": 600}))
        .await;
    let invite = started["result"]["pairing"].as_str().unwrap().to_owned();
    assert!(!invite.is_empty());
    host.friend2.pair_accept(&invite).await.unwrap();
    // The other direction: another device invites, this sidecar accepts.
    let other = host.net.add_node("OTHER-0005");
    let code = other.pair_start(600).await.unwrap();
    let accepted = host
        .request("friend.pairAccept", json!({"pairing": code}))
        .await;
    assert_eq!(
        accepted["result"],
        json!({"transport": {"kind": "p2p", "id": "OTHER-0005"}})
    );
    // The new contact is reported (it is in scope now).
    host.settle().await;
    let seen = host.notifications("friend.peerSeen");
    assert!(seen
        .iter()
        .any(|p| p["transport"]["id"] == "OTHER-0005" && p["online"] == true));
}

#[tokio::test(start_paused = true)]
async fn pair_failures_carry_a_data_code_and_retryable() {
    let mut host = HostSim::new();
    host.started().await;
    let wrong = host
        .request("friend.pairAccept", json!({"pairing": "nope"}))
        .await;
    assert_eq!(wrong["error"]["code"], -32000);
    assert_eq!(
        wrong["error"]["data"],
        json!({"code": "friends.pair-rejected", "retryable": false})
    );
    for params in [
        json!({"pairing": ""}),
        json!({"pairing": "x".repeat(2049)}),
        json!({}),
    ] {
        let bad = host.request("friend.pairAccept", params).await;
        assert_eq!(bad["error"]["code"], -32602);
        assert_eq!(bad["error"]["data"]["code"], "friends.bad-request");
    }
    for ttl in [0, 604_801] {
        let bad = host
            .request("friend.pairStart", json!({"ttlSeconds": ttl}))
            .await;
        assert_eq!(bad["error"]["code"], -32602);
    }
    host.net.drop_connection(&host.me);
    let down = host
        .request("friend.pairStart", json!({"ttlSeconds": 60}))
        .await;
    assert_eq!(down["error"]["code"], -32000);
    assert_eq!(
        down["error"]["data"],
        json!({"code": "friends.unavailable", "retryable": true})
    );
}

#[test]
fn every_wire_literal_equals_the_contract_names() {
    let friend_methods: Vec<&str> = METHODS
        .iter()
        .copied()
        .filter(|m| m.starts_with("friend."))
        .collect();
    assert_eq!(friend_methods, ALL_METHODS);
    assert_eq!(METHODS.len(), ALL_METHODS.len() + 2);
    assert!(METHODS.contains(&"initialize") && METHODS.contains(&"status"));
    assert_eq!(
        NOTIFICATIONS_IN,
        ["shutdown", "$/cancel", "hostParamsChanged"]
    );
    // The outgoing notification names are literals in `notify("...")` calls in wire.rs.
    let source = include_str!("../src/wire.rs");
    let mut notified: Vec<&str> = source
        .split("out.notify(\"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .collect();
    notified.sort_unstable();
    let mut expected: Vec<&str> = ALL_NOTIFICATIONS_OUT.to_vec();
    expected.push("statusChanged");
    expected.sort_unstable();
    assert_eq!(notified, expected);
}
