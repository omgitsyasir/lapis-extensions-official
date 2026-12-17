//! The op kinds new in lapis-core 0.1.0-beta.11 (lapis-sync.md section 3.9) pushed by one
//! device and pulled by another: two real [`P2pBackend`]s through the wire, on lapis-p2p's
//! in-process fake mesh.

mod support;

#[path = "../../lapis-p2p/tests/support/mod.rs"]
mod p2p;

use lapis_p2p::group::Limits;
use lapis_p2p_sync::{P2pBackend, Server};
use p2p::group_world::{engine_id, test_limits};
use p2p::remote_world::{RDev, RemoteWorld, RID};
use serde_json::{json, Value};
use support::{parsed, quiet};

/// One op of each kind, with odd spacing and number text so any re-encoding would show.
fn ops() -> String {
    let op = |n: u32, kind: &str, entity: &str, value: &str| {
        format!(
            r#"{{"opId" : "9e2a0000-0000-4000-8000-000000000001/000179732880000{n}-000000","schema":1,  "hlc":"000179732880000{n}-000000","deviceId":"9e2a0000-0000-4000-8000-000000000001","kind":"{kind}","entity":"{entity}","field":"","value":{value}}}"#
        )
    };
    [
        op(
            1,
            "userKey",
            "user-1",
            r#"{"publicKey":"AAAA","createdAtMs":1.0e3}"#,
        ),
        op(
            2,
            "deviceCertificate",
            "user-1/9e2a",
            r#"{"payload":"AAAA", "signature":"BBBB"}"#,
        ),
        op(
            3,
            "profile",
            "user-1",
            r#"{"payload":"Zoë","signature":"BBBB"}"#,
        ),
        op(4, "joinRequest", "request-1", r#"{"z":2 ,"a":1}"#),
    ]
    .join(",")
}

/// The `result` line of request `id`.
fn answer(server: &mut Server<'_>, id: u64, line: &str) -> String {
    let out = server.handle_line(line.as_bytes());
    let at = parsed(&out).iter().position(|m| m["id"] == id).unwrap();
    assert!(!out[at].contains("\"error\""), "{}", out[at]);
    out[at].clone()
}

fn start(server: &mut Server<'_>, i: usize) {
    let init = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": 1, "kind": "Remote", "deviceId": engine_id(i),
        "engineVersion": "0.1.0-beta.11", "remoteIds": [RID], "hostParams": {}}});
    answer(server, 1, &init.to_string());
}

#[test]
fn beta11_op_kinds_round_trip_with_identical_text() {
    let limits: Limits = test_limits();
    let mut world = RemoteWorld::new(2, limits);
    let (clock, pass) = (world.clock.clone(), world.timing.pass_interval);
    // The temp dirs stay alive until the end of the test.
    let RDev {
        remote: b,
        data: _b_data,
        recv: _b_recv,
        ..
    } = world.devs.pop().unwrap();
    let RDev {
        remote: a,
        data: _a_data,
        recv: _a_recv,
        ..
    } = world.devs.pop().unwrap();
    let (mut a, mut b) = (P2pBackend::new(a), P2pBackend::new(b));
    let mut a = Server::new(&mut a, quiet());
    let mut b = Server::new(&mut b, quiet());
    start(&mut a, 0);
    start(&mut b, 1);

    let ops = ops();
    let push = format!(
        r#"{{"jsonrpc":"2.0","id":2,"method":"pushOps","params":{{"remoteId":"{RID}","batchId":"7f9c0000-0000-4000-8000-000000000001","ops":[{ops}]}}}}"#
    );
    let pushed: Value = serde_json::from_str(&answer(&mut a, 2, &push)).unwrap();
    assert_eq!(pushed["result"], json!({"accepted": 4}));
    for _ in 0..8 {
        clock.advance(pass);
        a.tick();
        b.tick();
    }
    let pull = json!({"jsonrpc": "2.0", "id": 3, "method": "pullOps",
        "params": {"remoteId": RID, "cursor": null, "limit": 2000}});
    let raw = answer(&mut b, 3, &pull.to_string());
    assert!(raw.contains(&format!("\"ops\":[{ops}]")), "{raw}");
}
