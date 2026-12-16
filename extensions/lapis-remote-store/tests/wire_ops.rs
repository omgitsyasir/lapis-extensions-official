//! pushOps / pullOps on the wire: raw op text, idempotency, paging and budgets, and the
//! generic answers (unknown instance, unknown method, before initialize).

mod support;

use lapis_remote_store::{Device, EncryptionMode, MemorySecretStore, Store};
use serde_json::{json, Value};
use support::wire::{Wire, DEVICE, RID};

fn batch(n: usize) -> String {
    format!("7f9c0000-0000-4000-8000-{n:012}")
}

async fn push(w: &mut Wire, n: usize, ops: Value) -> Value {
    w.call(
        "pushOps",
        json!({"remoteId": RID, "batchId": batch(n), "ops": ops}),
    )
    .await
}

/// One page: (ops, cursor, more).
async fn pull(w: &mut Wire, cursor: Value, limit: u64) -> (Vec<Value>, String, bool) {
    let r = w
        .ok(
            "pullOps",
            json!({"remoteId": RID, "cursor": cursor, "limit": limit}),
        )
        .await;
    (
        r["ops"].as_array().unwrap().clone(),
        r["cursor"].as_str().unwrap().to_owned(),
        r["more"].as_bool().unwrap(),
    )
}

#[tokio::test]
async fn push_is_idempotent_and_op_text_round_trips_byte_for_byte() {
    let mut w = Wire::start();
    w.ready_fs("none").await;
    let odd = r#"{"opId" : "x/1",  "value":1.50e0, "nested":{"b":2 ,"a":1}}"#;
    let line = format!(
        r#"{{"jsonrpc":"2.0","id":7,"method":"pushOps","params":{{"remoteId":"{RID}","batchId":"{}","ops":[{odd}]}}}}"#,
        batch(1)
    );
    w.send_text(&line).await;
    assert_eq!(
        w.response(&json!(7)).await["result"],
        json!({"accepted": 1})
    );
    w.send_text(&line).await;
    assert_eq!(
        w.response(&json!(7)).await["result"],
        json!({"accepted": 1})
    );
    let (ops, _, more) = pull(&mut w, Value::Null, 2000).await;
    assert_eq!((ops.len(), more), (1, false));
    let raw = w.lines.last().unwrap();
    assert!(raw.contains(&format!("\"ops\":[{odd}]")), "{raw}");
    assert_eq!(
        push(&mut w, 2, json!([])).await["result"],
        json!({"accepted": 0})
    );
}

#[tokio::test]
async fn oversized_push_is_a_bad_request() {
    let mut w = Wire::start();
    w.ready_fs("none").await;
    let big = "x".repeat(7 * 1024 * 1024);
    let r = push(&mut w, 1, json!([{"blob": big}])).await;
    assert_eq!(r["error"]["data"]["code"], "remote.bad-request");
}

#[tokio::test]
async fn paging_with_a_limit_of_one() {
    let mut w = Wire::start();
    w.ready_fs("none").await;
    for n in 1..=3 {
        push(&mut w, n, json!([{"n": n}])).await;
    }
    let mut cursor = Value::Null;
    let mut seen = Vec::new();
    let mut mores = Vec::new();
    loop {
        let (ops, next, more) = pull(&mut w, cursor, 1).await;
        assert!(!next.is_empty() && next.bytes().all(|b| (0x20..0x7f).contains(&b)));
        seen.extend(ops);
        mores.push(more);
        cursor = json!(next);
        if !more {
            break;
        }
    }
    assert_eq!(seen, [json!({"n": 1}), json!({"n": 2}), json!({"n": 3})]);
    assert_eq!(mores, [true, true, false]);
}

#[tokio::test]
async fn pages_keep_to_six_mib_but_one_batch_always_fits() {
    let mut w = Wire::start();
    w.ready_fs("none").await;
    let four = "y".repeat(4 * 1024 * 1024);
    push(&mut w, 1, json!([{"a": four}])).await;
    push(&mut w, 2, json!([{"b": four}])).await;
    let (first, cursor, more) = pull(&mut w, Value::Null, 2000).await;
    assert_eq!((first.len(), more), (1, true));
    let (second, cursor, more) = pull(&mut w, json!(cursor), 2000).await;
    assert_eq!((second.len(), more), (1, false));
    // A batch with more ops than the limit still comes whole.
    push(&mut w, 3, json!([1, 2, 3])).await;
    let (ops, _, more) = pull(&mut w, json!(cursor), 1).await;
    assert_eq!((ops, more), (vec![json!(1), json!(2), json!(3)], false));
}

#[tokio::test]
async fn a_stored_batch_that_is_not_an_array_is_skipped_with_a_log() {
    let mut w = Wire::start();
    let root = w.ready_fs("none").await;
    // Another writer stored a batch that is not a JSON array.
    let cfg = serde_json::from_value(json!({"remoteId": RID,
        "backend": {"type": "fs", "root": root}, "encryption": "none"}))
    .unwrap();
    let store =
        Store::from_config(&cfg, std::sync::Arc::new(MemorySecretStore::default())).unwrap();
    assert_eq!(store.mode(), EncryptionMode::None);
    let device = Device {
        id: DEVICE.into(),
        name: DEVICE.into(),
    };
    store
        .push_ops(&device, "garbage", b"not json")
        .await
        .unwrap();
    push(&mut w, 2, json!([{"ok": true}])).await;
    let (ops, _, more) = pull(&mut w, Value::Null, 2000).await;
    assert_eq!((ops, more), (vec![json!({"ok": true})], false));
    let log = w.notification("log").await;
    let line = log["params"]["line"].as_str().unwrap();
    assert!(line.contains("skipped") && line.contains(DEVICE), "{line}");
}

#[tokio::test]
async fn bad_cursors_are_expired() {
    let mut w = Wire::start();
    w.ready_fs("none").await;
    for cursor in ["", "b:000001", "!!!"] {
        let params = json!({"remoteId": RID, "cursor": cursor, "limit": 10});
        assert_eq!(w.err_code("pullOps", params).await, "remote.cursor-expired");
    }
}

#[tokio::test]
async fn generic_answers() {
    let mut w = Wire::start();
    let root = w.fs_root("r");
    w.configure(json!({"backend": "fs", "root": root, "encryption": "none"}))
        .await;
    let r = push(&mut w, 1, json!([1])).await;
    assert_eq!(r["error"]["data"]["code"], "remote.bad-request", "{r}");
    w.init(json!({})).await;
    let other =
        json!({"remoteId": "aaaa0000-0000-4000-8000-000000000009", "cursor": null, "limit": 1});
    assert_eq!(
        w.err_code("pullOps", other).await,
        "remote.unknown-instance"
    );
    for method in ["compact", "x.anything", "nope"] {
        let r = w.call(method, json!({})).await;
        assert_eq!(
            r["error"],
            json!({"code": -32601, "message": "method not found"})
        );
    }
    // Garbage lines are skipped without an answer; the next request still works.
    w.send_text("not json").await;
    w.send_text("[1,2]").await;
    assert_eq!(
        w.ok("status", json!({"remoteId": RID})).await["state"],
        "ok"
    );
    assert!(w.log_text().contains("not a JSON-RPC object"));
}
