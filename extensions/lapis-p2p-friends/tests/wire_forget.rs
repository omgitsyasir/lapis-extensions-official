//! `friend.forgetPeer` over the wire.

mod support;

use lapis_p2p_friends::channel::AppChannel;
use serde_json::json;
use support::host::HostSim;

fn transport(id: &str) -> serde_json::Value {
    json!({ "transport": { "kind": "p2p", "id": id } })
}

#[tokio::test(start_paused = true)]
async fn forget_peer_is_served_on_the_wire() {
    let mut host = HostSim::new();
    host.started().await;
    let answer = host
        .request("friend.forgetPeer", transport("OWN-0004"))
        .await;
    assert_eq!(answer["result"], json!({ "removed": false }));
    // `deferred` is absent when false.
    let answer = host
        .request("friend.forgetPeer", transport("FRIEND-0002"))
        .await;
    assert_eq!(answer["result"], json!({ "removed": true }));
    let left = host.me.peers().await.unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(&left[0].device_id, host.own.id());
}

#[tokio::test(start_paused = true)]
async fn forget_peer_without_a_transport_is_32602_bad_request() {
    let mut host = HostSim::new();
    host.started().await;
    for params in [
        json!({}),
        json!(null),
        json!({ "transport": "FRIEND-0002" }),
        json!({ "transport": { "kind": "p2p" } }),
        transport(""),
    ] {
        let answer = host.request("friend.forgetPeer", params.clone()).await;
        assert_eq!(answer["error"]["code"], -32602, "{params}");
        assert_eq!(answer["error"]["data"]["code"], "friends.bad-request");
    }
    assert_eq!(host.me.peers().await.unwrap().len(), 2);
}
