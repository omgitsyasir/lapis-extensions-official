//! Wire edges with a scripted backend: unknown methods, bad lines and params, order rules,
//! `$/cancel`, host params, parked answers, the outgoing line limit and `serve`.

mod support;

use std::sync::mpsc;
use std::sync::{Arc, Mutex};

use lapis_p2p_sync::wire::frame::Line;
use lapis_p2p_sync::{serve, LogFn, Outgoing, Reply, Request, Server};
use serde_json::{json, Value};
use support::{initialize_line, ok, parsed, quiet, ScriptedBackend, RID};

fn status() -> Request {
    Request::Status {
        remote_id: RID.to_owned(),
    }
}

fn line(id: Value, method: &str, params: Value) -> Vec<u8> {
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
        .to_string()
        .into_bytes()
}

fn note(method: &str, params: Value) -> Vec<u8> {
    json!({"jsonrpc": "2.0", "method": method, "params": params})
        .to_string()
        .into_bytes()
}

fn started(server: &mut Server<'_>) {
    let out = parsed(&server.handle_line(initialize_line().as_bytes()));
    assert_eq!(out[0]["result"], json!({"protocolVersion": 1}));
}

fn recording() -> (LogFn, Arc<Mutex<Vec<String>>>) {
    let lines = Arc::new(Mutex::new(Vec::new()));
    let sink = lines.clone();
    let log: LogFn = Arc::new(move |l: &str| sink.lock().unwrap().push(l.to_owned()));
    (log, lines)
}

#[test]
fn unknown_and_absent_methods_answer_method_not_found_with_the_same_id() {
    let mut b = ScriptedBackend::new();
    let mut server = Server::new(&mut b, quiet());
    started(&mut server);
    for (id, method) in [
        (json!(2), "authorize"),
        (json!(3), "unlock"),
        (json!(4), "lock"),
        (json!(5), "compact"),
        (json!("a"), "nope"),
    ] {
        let out = parsed(&server.handle_line(&line(id.clone(), method, json!({"remoteId": RID}))));
        assert_eq!(out.len(), 1);
        assert_eq!(out[0]["id"], id);
        assert_eq!(out[0]["error"]["code"], -32601, "{method}");
    }
    assert_eq!(b.received.len(), 1);
}

#[test]
fn bad_lines_get_no_output_and_the_server_goes_on() {
    let mut b = ScriptedBackend::new().expect(status(), ok(json!({"state": "ok"})));
    let (log, logged) = recording();
    let mut server = Server::new(&mut b, log);
    started(&mut server);
    for bad in [
        &b"not json"[..],
        b"[{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"status\"}]",
        b"{\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{}}",
        b"   ",
        b"",
    ] {
        assert!(server.handle_line(bad).is_empty());
    }
    assert_eq!(logged.lock().unwrap().len(), 3);
    let out = parsed(&server.handle_line(&line(json!(9), "status", json!({"remoteId": RID}))));
    assert_eq!(out[0]["result"], json!({"state": "ok"}));
}

#[test]
fn undecodable_params_answer_invalid_params_and_unknown_members_are_ignored() {
    let mut b = ScriptedBackend::new().expect(status(), ok(json!({"state": "ok"})));
    let mut server = Server::new(&mut b, quiet());
    started(&mut server);
    for (method, params) in [
        ("status", json!({"remoteId": 7})),
        ("status", json!("x")),
        (
            "pushOps",
            json!({"remoteId": RID, "batchId": "b", "ops": {"a": 1}}),
        ),
        ("pullOps", json!({"remoteId": RID, "cursor": null})),
        (
            "putBlob",
            json!({"remoteId": RID, "hash": "h", "path": "/p"}),
        ),
    ] {
        let out = parsed(&server.handle_line(&line(json!(2), method, params)));
        assert_eq!(out[0]["error"]["code"], -32602, "{method}");
        assert!(out[0]["error"].get("data").is_none());
    }
    let extra = json!({"remoteId": RID, "future": [1, 2], "kind": "x"});
    let out = parsed(&server.handle_line(&line(json!(3), "status", extra)));
    assert_eq!(out[0]["result"]["state"], "ok");
}

#[test]
fn requests_before_initialize_are_bad_requests() {
    let mut b = ScriptedBackend::new();
    let mut server = Server::new(&mut b, quiet());
    let out = parsed(&server.handle_line(&line(json!(1), "status", json!({"remoteId": RID}))));
    assert_eq!(out[0]["error"]["data"]["code"], "remote.bad-request");
    assert!(server.tick().is_empty(), "no tick before initialize");
    assert!(b.received.is_empty());
}

#[test]
fn cancel_of_a_parked_request_drops_its_answer_and_unknown_ids_are_ignored() {
    let get = Request::GetBlob {
        remote_id: RID.to_owned(),
        hash: "a".repeat(64),
        path: "/tmp/x".into(),
    };
    let mut b = ScriptedBackend::new().expect(get, Vec::new());
    let mut server = Server::new(&mut b, quiet());
    started(&mut server);
    let params = json!({"remoteId": RID, "hash": "a".repeat(64), "path": "/tmp/x"});
    assert!(server
        .handle_line(&line(json!(5), "getBlob", params))
        .is_empty());
    assert!(server
        .handle_line(&note("$/cancel", json!({"id": 77})))
        .is_empty());
    assert!(server
        .handle_line(&note("$/cancel", json!({"id": 5})))
        .is_empty());
    drop(server);
    assert_eq!(b.cancelled, [2]);
    b.queued = vec![
        Outgoing::Progress(2, 1, Some(1)),
        Outgoing::Response(2, Ok(Reply::Value(json!({"sizeBytes": 1})))),
        Outgoing::Log("still here".to_owned()),
    ];
    let mut server = Server::new(&mut b, quiet());
    started(&mut server);
    let out = parsed(&server.tick());
    assert_eq!(
        out,
        [json!({"jsonrpc": "2.0", "method": "log", "params": {"line": "still here"}})]
    );
}

#[test]
fn host_params_changed_and_unknown_notifications_have_no_output() {
    let mut b = ScriptedBackend::new();
    let mut server = Server::new(&mut b, quiet());
    started(&mut server);
    let secret = json!({"hostParams": {"oauthClients": {"x": {"clientSecret": "s"}}}});
    assert!(server
        .handle_line(&note("hostParamsChanged", secret))
        .is_empty());
    assert!(server
        .handle_line(&note("hostParamsChanged", json!(1)))
        .is_empty());
    assert!(server.handle_line(&note("event", json!({}))).is_empty());
    assert!(!server.closed());
}

#[test]
fn parked_answers_arrive_through_tick_with_progress_first() {
    let get = Request::GetBlob {
        remote_id: RID.to_owned(),
        hash: "b".repeat(64),
        path: "/tmp/y".into(),
    };
    let mut b = ScriptedBackend::new().expect(get, Vec::new());
    b.queued = vec![
        Outgoing::Progress(2, 9, Some(9)),
        Outgoing::Response(2, Ok(Reply::Value(json!({"sizeBytes": 9})))),
        Outgoing::Response(42, Ok(Reply::Value(json!({})))),
    ];
    let mut server = Server::new(&mut b, quiet());
    started(&mut server);
    let params = json!({"remoteId": RID, "hash": "b".repeat(64), "path": "/tmp/y"});
    assert!(server
        .handle_line(&line(json!(8), "getBlob", params))
        .is_empty());
    let out = parsed(&server.tick());
    assert_eq!(out.len(), 2, "an answer for an unknown token is dropped");
    assert_eq!(
        out[0]["params"],
        json!({"requestId": 8, "bytesDone": 9, "bytesTotal": 9})
    );
    assert_eq!(out[1]["result"], json!({"sizeBytes": 9}));
}

#[test]
fn an_oversized_result_becomes_remote_failed_and_a_big_notification_is_dropped() {
    let big = format!("{{\"x\":\"{}\"}}", "y".repeat(9 << 20));
    let mut b =
        ScriptedBackend::new().expect(status(), vec![Outgoing::Response(0, Ok(Reply::Raw(big)))]);
    b.queued = vec![Outgoing::Log("z".repeat(9 << 20))];
    let (log, logged) = recording();
    let mut server = Server::new(&mut b, log);
    started(&mut server);
    let out = parsed(&server.handle_line(&line(json!(2), "status", json!({"remoteId": RID}))));
    assert_eq!(out[0]["error"]["data"]["code"], "remote.failed");
    assert!(server.tick().is_empty());
    assert!(logged.lock().unwrap()[0].contains("dropped a log notification"));
}

#[test]
fn serve_stops_at_shutdown_and_at_the_end_of_input() {
    for last in [Some(note("shutdown", json!({}))), None] {
        let mut b = ScriptedBackend::new();
        let (tx, rx) = mpsc::channel();
        tx.send(Line::Text(initialize_line().into_bytes())).unwrap();
        tx.send(Line::TooLong).unwrap();
        match &last {
            Some(text) => tx.send(Line::Text(text.clone())).unwrap(),
            None => tx.send(Line::Eof).unwrap(),
        }
        let mut out = Vec::new();
        serve(&rx, &mut out, &mut b, quiet()).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(text.ends_with('\n') && text.lines().count() == 1, "{text}");
        let v: Value = serde_json::from_str(text.trim_end()).unwrap();
        assert_eq!(
            v,
            json!({"jsonrpc": "2.0", "id": 1, "result": {"protocolVersion": 1}})
        );
        assert!(b.shut);
    }
}
