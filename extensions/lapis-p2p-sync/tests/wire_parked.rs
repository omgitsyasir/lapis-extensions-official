//! Parked `getBlob` answers on `forget` and their drop on `shutdown`, over the in-process wire
//! with the scripted backend.

mod support;

use lapis_p2p_sync::{Outgoing, Reply, Request, RpcError, Server};
use serde_json::{json, Value};
use support::{initialize_line, parsed, quiet, ScriptedBackend, ME, RID};

/// The token the wire gives the getBlob (initialize takes 1).
const GET_TOKEN: u64 = 2;

fn get_blob() -> Request {
    Request::GetBlob {
        remote_id: RID.to_owned(),
        hash: "c".repeat(64),
        path: "/tmp/z".into(),
    }
}

fn line(id: u64, method: &str, params: Value) -> Vec<u8> {
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
        .to_string()
        .into_bytes()
}

/// Initializes and parks a getBlob with id 5.
fn parked(server: &mut Server<'_>) {
    let out = parsed(&server.handle_line(initialize_line().as_bytes()));
    assert_eq!(out[0]["result"], json!({"protocolVersion": 1}));
    let params = json!({"remoteId": RID, "hash": "c".repeat(64), "path": "/tmp/z"});
    assert!(server.handle_line(&line(5, "getBlob", params)).is_empty());
}

fn late_answer() -> Outgoing {
    Outgoing::Response(GET_TOKEN, Ok(Reply::Value(json!({"sizeBytes": 1}))))
}

#[test]
fn forget_answers_a_parked_get_blob_before_its_own_result() {
    let forget = Request::Forget {
        remote_id: RID.to_owned(),
    };
    let answers = vec![
        Outgoing::Response(GET_TOKEN, Err(RpcError::unknown_instance())),
        Outgoing::Response(ME, Ok(Reply::Value(json!({})))),
    ];
    let mut b = ScriptedBackend::new()
        .expect(get_blob(), Vec::new())
        .expect(forget, answers);
    b.queued = vec![late_answer()];
    let mut server = Server::new(&mut b, quiet());
    parked(&mut server);
    let out = parsed(&server.handle_line(&line(6, "forget", json!({"remoteId": RID}))));
    assert_eq!(out.len(), 2, "{out:?}");
    assert_eq!(out[0]["id"], 5);
    assert_eq!(out[0]["error"]["data"]["code"], "remote.unknown-instance");
    assert_eq!(out[1]["id"], 6);
    assert_eq!(out[1]["result"], json!({}));
    assert!(server.tick().is_empty(), "id 5 is answered once");
}

#[test]
fn shutdown_drops_a_parked_get_blob_unanswered() {
    let mut b = ScriptedBackend::new().expect(get_blob(), Vec::new());
    b.queued = vec![late_answer()];
    let mut server = Server::new(&mut b, quiet());
    parked(&mut server);
    let shutdown = json!({"jsonrpc": "2.0", "method": "shutdown"}).to_string();
    assert!(server.handle_line(shutdown.as_bytes()).is_empty());
    assert!(server.closed());
    assert!(server.tick().is_empty());
    drop(server);
    assert!(b.shut);
    assert_eq!(b.queued.len(), 1, "the queued answer is never written");
}
