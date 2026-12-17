//! Core's vendored Remote fixtures replayed through the real wire ([`Server`]) with a
//! scripted backend: the typed request decoded from every send must equal the script, and
//! the output must match the expects. Methods this remote does not have (`authorize`,
//! `unlock`, `lock`) are checked for shape only, plus the -32601 the real dispatch answers.
//! Sync methods are in `conformance_sync.rs`; the guard here fails on an uncovered fixture.

mod support;

use lapis_p2p_sync::{Request, RpcError, Server};
use serde_json::{json, Value};
use support::fixture::{dir, steps, Replay};
use support::{fail, ok, parsed, quiet, ScriptedBackend, RID};

/// Every Remote fixture file and the test that replays it (here or in `conformance_sync.rs`).
const COVERED: &[&str] = &[
    "authorize/denied",
    "authorize/ok",
    "configure/host-params",
    "configure/invalid-config",
    "configure/ok",
    "forget/ok",
    "getBlob/not-found",
    "getBlob/ok",
    "hasBlobs/ok",
    "initialize/host-params",
    "initialize/ok",
    "initialize/protocol-mismatch",
    "lock/ok",
    "pullOps/cursor-expired",
    "pullOps/pages",
    "pullOps/settings-ops",
    "pushOps/ok",
    "putBlob/ok",
    "remote-cancel/cancel",
    "remote-notifications/notifications",
    "shutdown/ok",
    "status/auth-required",
    "status/ok",
    "test/ok",
    "unlock/not-initialized",
    "unlock/ok",
];

/// The vendored fixtures of other kinds (Service exchanges, a provider's presenceText),
/// replayed by lapis-discord, lapis-meta-steam and lapis-p2p-friends. Listed by name, so a new Remote fixture
/// still fails the guard.
const NOT_REMOTE: &[&str] = &[
    "friends/errors",
    "friends/forget-peer",
    "friends/notifications",
    "friends/pair",
    "friends/send",
    "friends/send-own",
    "initialize/service",
    "initialize/service-language",
    "presenceText/empty",
    "presenceText/english",
    "presenceText/ok",
    "presenceText/over-limit",
    "presenceText/unsupported",
    "service-events/achievement-unlocked",
    "service-events/events-dropped",
    "service-events/game-changed",
    "service-events/game-extension-settings-changed",
    "service-events/rich-presence",
    "service-events/run-attributes-changed",
    "service-events/run-ended",
    "service-events/run-pids-changed",
    "service-events/run-started",
    "service-events/stats-updated",
    "service-requests/get-game",
    "service-requests/get-game-not-found",
    "service-requests/get-presence-text",
    "service-requests/get-presence-text-null",
    "service-requests/no-library",
    "service-requests/rate-limited",
    "service-requests/unknown-method",
];

fn replay(name: &str, backend: &mut ScriptedBackend) {
    let mut server = Server::new(backend, quiet());
    Replay::new(name).run(&mut server);
}

fn rid(f: fn(String) -> Request) -> Request {
    f(RID.to_owned())
}

#[test]
fn every_vendored_remote_fixture_is_covered() {
    let mut found = Vec::new();
    for method in std::fs::read_dir(dir()).unwrap() {
        let method = method.unwrap();
        for file in std::fs::read_dir(method.path()).unwrap() {
            let name = file.unwrap().file_name().to_string_lossy().into_owned();
            let case = name.strip_suffix(".json").unwrap().to_owned();
            found.push(format!("{}/{case}", method.file_name().to_string_lossy()));
        }
    }
    found.sort();
    let mut want: Vec<&str> = COVERED.iter().chain(NOT_REMOTE).copied().collect();
    want.sort_unstable();
    assert_eq!(found, want);
}

#[test]
fn initialize_ok_replays_and_decodes_the_device_and_remotes() {
    let mut b = ScriptedBackend::new();
    replay("initialize/ok", &mut b);
    let want = Request::Initialize {
        device_id: Some("9e2a0000-0000-4000-8000-000000000001".to_owned()),
        remote_ids: vec![RID.to_owned()],
    };
    assert_eq!(b.received[0].1, want);
}

#[test]
fn initialize_host_params_replays_and_drops_them() {
    let mut b = ScriptedBackend::new();
    replay("initialize/host-params", &mut b);
    assert_eq!(b.received.len(), 1);
}

/// Host behaviour: core kills a sidecar answering another version. This sidecar always
/// answers 1, so the fixture's `2` is never produced.
#[test]
fn initialize_protocol_mismatch_shape_this_sidecar_answers_one() {
    let mut b = ScriptedBackend::new();
    let mut server = Server::new(&mut b, quiet());
    let send = &steps("initialize/protocol-mismatch")[0]["send"];
    let out = parsed(&server.handle_line(send.to_string().as_bytes()));
    assert_eq!(
        out,
        [json!({"jsonrpc": "2.0", "id": 1, "result": {"protocolVersion": 1}})]
    );
    let want = &steps("initialize/protocol-mismatch")[1]["expect"];
    assert_eq!(want["result"]["protocolVersion"], 2);
}

#[test]
fn configure_ok_replays() {
    let mut b =
        ScriptedBackend::new().expect(rid(|r| Request::Configure { remote_id: r }), ok(json!({})));
    replay("configure/ok", &mut b);
    assert!(b.script.is_empty());
}

#[test]
fn configure_host_params_replays_and_ignores_them() {
    let configure = || rid(|r| Request::Configure { remote_id: r });
    let mut b = ScriptedBackend::new()
        .expect(configure(), ok(json!({})))
        .expect(configure(), ok(json!({})));
    replay("configure/host-params", &mut b);
    assert!(b.script.is_empty());
}

/// This remote has no instance config to refuse (an empty `instanceSchema`); the error
/// envelope with `data.paths` is what the wire would send for one.
#[test]
fn configure_invalid_config_shape_with_paths() {
    let e = RpcError {
        paths: Some(vec!["/bucket".to_owned()]),
        ..RpcError::remote("remote.invalid-config", "bucket is empty")
    };
    let mut b =
        ScriptedBackend::new().expect(rid(|r| Request::Configure { remote_id: r }), fail(e));
    replay("configure/invalid-config", &mut b);
}

#[test]
fn forget_ok_replays() {
    let mut b =
        ScriptedBackend::new().expect(rid(|r| Request::Forget { remote_id: r }), ok(json!({})));
    replay("forget/ok", &mut b);
}

#[test]
fn test_ok_replays_both_answers() {
    let test = || rid(|r| Request::Test { remote_id: r });
    let mut b = ScriptedBackend::new()
        .expect(test(), ok(json!({"ok": true})))
        .expect(
            test(),
            ok(json!({"ok": false, "message": "the bucket does not exist"})),
        );
    replay("test/ok", &mut b);
}

/// Shape only: the fixture carries usedBytes/quotaBytes, which this sidecar never sends.
#[test]
fn status_ok_shape_replays() {
    let result = steps("status/ok")[1]["expect"]["result"].clone();
    let mut b =
        ScriptedBackend::new().expect(rid(|r| Request::Status { remote_id: r }), ok(result));
    replay("status/ok", &mut b);
}

#[test]
fn status_auth_required_shape_replays() {
    let result = steps("status/auth-required")[1]["expect"]["result"].clone();
    let mut b =
        ScriptedBackend::new().expect(rid(|r| Request::Status { remote_id: r }), ok(result));
    replay("status/auth-required", &mut b);
}

#[test]
fn shutdown_ok_replays_and_shuts_the_backend_down() {
    let mut b = ScriptedBackend::new();
    replay("shutdown/ok", &mut b);
    assert!(b.shut);
}

/// `authorize`, `unlock` and `lock` belong to remotes with accounts or passphrases. Their
/// fixtures are checked for envelope shape; the real dispatch answers each send -32601.
fn shape_only_answers_method_not_found(name: &str) {
    let mut b = ScriptedBackend::new();
    let mut server = Server::new(&mut b, quiet());
    server.handle_line(support::initialize_line().as_bytes());
    for step in steps(name) {
        if let Some(send) = step.get("send") {
            assert_eq!(send["jsonrpc"], "2.0");
            assert!(send["id"].is_u64() && send["method"].is_string(), "{send}");
            assert!(send["params"]["remoteId"].is_string());
            let out = parsed(&server.handle_line(send.to_string().as_bytes()));
            assert_eq!(out.len(), 1, "{out:?}");
            assert_eq!(out[0]["id"], send["id"]);
            assert_eq!(
                out[0]["error"],
                json!({"code": -32601, "message": "method not found"})
            );
        } else {
            let want = &step["expect"];
            assert_eq!(want["jsonrpc"], "2.0");
            let is_result = want.get("result").is_some_and(Value::is_object);
            let is_error = want["error"]["data"]["code"].is_string();
            let is_note = want["method"].is_string() && want["params"].is_object();
            assert!(is_result || is_error || is_note, "{want}");
        }
    }
    assert!(b.received.len() == 1, "only initialize reached the backend");
}

#[test]
fn authorize_ok_shape_answers_method_not_found() {
    shape_only_answers_method_not_found("authorize/ok");
}

#[test]
fn authorize_denied_shape_answers_method_not_found() {
    shape_only_answers_method_not_found("authorize/denied");
}

#[test]
fn unlock_ok_shape_answers_method_not_found() {
    shape_only_answers_method_not_found("unlock/ok");
}

#[test]
fn unlock_not_initialized_shape_answers_method_not_found() {
    shape_only_answers_method_not_found("unlock/not-initialized");
}

#[test]
fn lock_ok_shape_answers_method_not_found() {
    shape_only_answers_method_not_found("lock/ok");
}
