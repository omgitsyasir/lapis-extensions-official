//! The op kinds new in lapis-core 0.1.0-beta.11 (lapis-sync.md section 3.9) pass through the
//! store as text: it never reads an op's `kind`.

mod support;

use serde_json::{json, Value};
use support::wire::{Wire, RID};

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

#[tokio::test]
async fn beta11_op_kinds_round_trip_with_identical_text() {
    let mut w = Wire::start();
    w.ready_fs("none").await;
    let ops = ops();
    let line = format!(
        r#"{{"jsonrpc":"2.0","id":7,"method":"pushOps","params":{{"remoteId":"{RID}","batchId":"7f9c0000-0000-4000-8000-000000000001","ops":[{ops}]}}}}"#
    );
    w.send_text(&line).await;
    assert_eq!(
        w.response(&json!(7)).await["result"],
        json!({"accepted": 4})
    );
    let params = json!({"remoteId": RID, "cursor": Value::Null, "limit": 2000});
    assert_eq!(w.ok("pullOps", params).await["more"], false);
    let raw = w.lines.last().unwrap();
    assert!(raw.contains(&format!("\"ops\":[{ops}]")), "{raw}");
}
