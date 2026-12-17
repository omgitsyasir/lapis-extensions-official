//! Core's vendored Remote fixtures for ops, blobs, `$/cancel` and notifications, replayed
//! through the real wire with a scripted backend (see `conformance.rs`).

mod support;

use std::path::PathBuf;

use lapis_p2p_sync::wire::sync::page_json;
use lapis_p2p_sync::{Outgoing, Reply, Request, RpcError, Server};
use serde_json::json;
use support::fixture::{sent_params, steps, Replay};
use support::{fail, ok, quiet, ScriptedBackend, ME, RID};

fn replay(name: &str, backend: &mut ScriptedBackend) {
    let mut server = Server::new(backend, quiet());
    Replay::new(name).run(&mut server);
}

fn text(p: &serde_json::Value, key: &str) -> String {
    p[key].as_str().unwrap().to_owned()
}

#[test]
fn push_ops_ok_replays_with_the_op_text_unchanged() {
    let p = sent_params("pushOps/ok", "pushOps");
    let want = Request::PushOps {
        remote_id: RID.to_owned(),
        batch_id: text(&p, "batchId"),
        ops: p["ops"].to_string(),
        count: 2,
    };
    let mut b = ScriptedBackend::new().expect(want, ok(json!({"accepted": 2})));
    replay("pushOps/ok", &mut b);
    assert!(b.script.is_empty());
}

#[test]
fn pull_ops_pages_replays_from_raw_batches() {
    let s = steps("pullOps/pages");
    let page = |i: usize| {
        let r = &s[i]["expect"]["result"];
        let batch = r["ops"].to_string();
        let raw = page_json(&[batch], r["cursor"].as_str().unwrap(), r["more"] == true);
        vec![Outgoing::Response(ME, Ok(Reply::Raw(raw)))]
    };
    let pull = |cursor: Option<&str>| Request::PullOps {
        remote_id: RID.to_owned(),
        cursor: cursor.map(str::to_owned),
        limit: 2000,
    };
    let mut b = ScriptedBackend::new()
        .expect(pull(None), page(1))
        .expect(pull(Some("b:000417")), page(3));
    replay("pullOps/pages", &mut b);
    assert!(b.script.is_empty());
}

/// Settings maps (a null value, a tombstone, extensionConfig and hostSettings ops) reach the
/// host exactly as the backend's batch holds them.
#[test]
fn pull_ops_settings_ops_pass_through() {
    let s = steps("pullOps/settings-ops");
    let r = &s[1]["expect"]["result"];
    let raw = page_json(
        &[r["ops"].to_string()],
        r["cursor"].as_str().unwrap(),
        false,
    );
    let pull = Request::PullOps {
        remote_id: RID.to_owned(),
        cursor: None,
        limit: 2000,
    };
    let mut b =
        ScriptedBackend::new().expect(pull, vec![Outgoing::Response(ME, Ok(Reply::Raw(raw)))]);
    replay("pullOps/settings-ops", &mut b);
    assert!(b.script.is_empty());
}

#[test]
fn pull_ops_cursor_expired_replays() {
    let pull = |cursor: Option<&str>| Request::PullOps {
        remote_id: RID.to_owned(),
        cursor: cursor.map(str::to_owned),
        limit: 2000,
    };
    let empty = page_json(&[], "b:000500", false);
    let mut b = ScriptedBackend::new()
        .expect(pull(Some("b:000001")), fail(RpcError::cursor_expired()))
        .expect(
            pull(None),
            vec![Outgoing::Response(ME, Ok(Reply::Raw(empty)))],
        );
    replay("pullOps/cursor-expired", &mut b);
}

#[test]
fn has_blobs_ok_replays() {
    let p = sent_params("hasBlobs/ok", "hasBlobs");
    let hashes: Vec<String> = serde_json::from_value(p["hashes"].clone()).unwrap();
    let present = json!({"present": [hashes[0]]});
    let want = Request::HasBlobs {
        remote_id: RID.to_owned(),
        hashes,
    };
    let mut b = ScriptedBackend::new().expect(want, ok(present));
    replay("hasBlobs/ok", &mut b);
}

#[test]
fn put_blob_ok_replays_with_progress() {
    let p = sent_params("putBlob/ok", "putBlob");
    let want = Request::PutBlob {
        remote_id: RID.to_owned(),
        hash: text(&p, "hash"),
        size_bytes: 4096,
        path: PathBuf::from(text(&p, "path")),
    };
    let out = vec![
        Outgoing::Progress(ME, 0, Some(4096)),
        Outgoing::Progress(ME, 4096, Some(4096)),
        Outgoing::Response(ME, Ok(Reply::Value(json!({})))),
    ];
    let mut b = ScriptedBackend::new().expect(want, out);
    replay("putBlob/ok", &mut b);
}

fn get_request(name: &str) -> Request {
    let p = sent_params(name, "getBlob");
    Request::GetBlob {
        remote_id: RID.to_owned(),
        hash: text(&p, "hash"),
        path: PathBuf::from(text(&p, "path")),
    }
}

#[test]
fn get_blob_ok_replays_progress_then_result() {
    let out = vec![
        Outgoing::Progress(ME, 512, Some(512)),
        Outgoing::Response(ME, Ok(Reply::Value(json!({"sizeBytes": 512})))),
    ];
    let mut b = ScriptedBackend::new().expect(get_request("getBlob/ok"), out);
    replay("getBlob/ok", &mut b);
}

#[test]
fn get_blob_ok_replays_when_parked_and_answered_by_tick() {
    // The scripted backend parks the request (token 2; initialize took 1) and the answer
    // comes from the first tick.
    let mut b = ScriptedBackend::new().expect(get_request("getBlob/ok"), Vec::new());
    b.queued = vec![
        Outgoing::Progress(2, 512, Some(512)),
        Outgoing::Response(2, Ok(Reply::Value(json!({"sizeBytes": 512})))),
    ];
    replay("getBlob/ok", &mut b);
    assert_eq!(b.received[1].0, 2);
}

#[test]
fn get_blob_not_found_replays() {
    let e = RpcError::blob_not_found("no such blob");
    let mut b = ScriptedBackend::new().expect(get_request("getBlob/not-found"), fail(e));
    replay("getBlob/not-found", &mut b);
}

#[test]
fn remote_cancel_replays_and_cancels_the_parked_pull() {
    let pull = Request::PullOps {
        remote_id: RID.to_owned(),
        cursor: None,
        limit: 2000,
    };
    let status = Request::Status {
        remote_id: RID.to_owned(),
    };
    let mut b = ScriptedBackend::new()
        .expect(pull, Vec::new())
        .expect(status, ok(json!({"state": "ok"})));
    replay("remote-cancel/cancel", &mut b);
    let pull_token = b.received[1].0;
    assert_eq!(b.cancelled, [pull_token]);
}

#[test]
fn remote_notifications_replays_from_tick() {
    let s = steps("remote-notifications/notifications");
    let mut status = s[3]["expect"]["params"].clone();
    status.as_object_mut().unwrap().remove("remoteId");
    let mut b = ScriptedBackend::new();
    b.queued = vec![
        Outgoing::RemoteChanged(RID.to_owned()),
        Outgoing::StatusChanged(RID.to_owned(), status),
        Outgoing::Log("connected to 3 peers".to_owned()),
    ];
    replay("remote-notifications/notifications", &mut b);
}
