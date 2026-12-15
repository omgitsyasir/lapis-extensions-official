//! The typed daemon wrappers and the event connection against the strict fake mesh.

mod support;

use std::time::Duration;

use lapis_p2p::daemon::api::{self, Role};
use lapis_p2p::daemon::api_transfer::{self, PullFile};
use lapis_p2p::daemon::{events, Daemon, DaemonInfo, DaemonInput, RpcError};
use lapis_p2p::group::{GroupError, GroupErrorCode};
use serde_json::json;
use support::fake_mesh::Mesh;
use support::wire::TestConnector;

const A: &str = "DEVA-AAAA";
const B: &str = "DEVB-BBBB";

fn mesh() -> (Mesh, tempfile::TempDir, support::fake_mesh::FakeNode) {
    let mesh = Mesh::new();
    let dir = tempfile::tempdir().unwrap();
    let a = mesh.add_device(A, &dir.path().join("a-recv"));
    mesh.add_device(B, &dir.path().join("b-recv"));
    (mesh, dir, a)
}

#[test]
fn wrappers_send_exact_params_the_strict_fake_accepts() {
    let (mesh, dir, a) = mesh();
    mesh.trust(A, B, "restricted");
    mesh.link(A, B, true);

    let peers = api::peers_list(&a).unwrap();
    assert_eq!(peers.len(), 1);
    assert!(peers[0].online() && peers[0].role == "restricted");
    assert_eq!(api::peer_role(&a, B, Role::Full).unwrap().role, "full");
    assert_eq!(api::peer_set_name(&a, B, "Laptop").unwrap().name, "Laptop");

    api::config_set(&a, "/extensions/dev.lapis.sync", &json!({"v":1})).unwrap();
    let got = api::config_get(&a, Some("/extensions/dev.lapis.sync")).unwrap();
    assert_eq!(got, json!({"v":1}));
    assert_eq!(
        api::config_get(&a, None).unwrap()["extensions"]["dev.lapis.sync"]["v"],
        1
    );
    api::config_unset(&a, "/extensions/dev.lapis.sync").unwrap();
    match api::config_get(&a, Some("/extensions/dev.lapis.sync")) {
        Err(RpcError::Rpc {
            code: -32602,
            message,
        }) => {
            assert!(message.contains("config path not found"))
        }
        other => panic!("{other:?}"),
    }

    let invite = api::pair_start_invite(&a, Some(60)).unwrap();
    assert!(invite.uri.starts_with("lapis://pair"));
    api::pair_cancel(&a, &invite.session_id).unwrap();
    api::peers_remove(&a, B).unwrap();
    assert!(api::peers_list(&a).unwrap().is_empty());

    let file = dir.path().join("f.json");
    std::fs::write(&file, b"{}").unwrap();
    let sent = api_transfer::transfer_send(&a, B, &file).unwrap();
    assert_eq!(sent.state, "offered");
    let into = dir.path().join("in");
    let pull = PullFile {
        peer: B,
        share_ref: "lapis-sync/heads/x.json",
        directory: &into,
        auto_sources: false,
    };
    assert_eq!(
        api_transfer::transfer_pull_file(&a, &pull).unwrap().state,
        "requested"
    );
    api_transfer::transfer_cancel(&a, &sent.id).unwrap();
    assert_eq!(api_transfer::transfer_list(&a).unwrap().len(), 2);

    let methods: Vec<String> = mesh.calls(A).into_iter().map(|(m, _)| m).collect();
    assert!(methods.contains(&"v1.pair.start".to_owned()));
    assert_eq!(
        mesh.calls_of(A, "v1.pair.start")[0],
        json!({"mode":"invite","ttlSeconds":60})
    );
    assert_eq!(
        mesh.calls_of(A, "v1.transfer.pull")[0],
        json!({"peer":B,"share":"lapis-sync/heads/x.json","directory":into.to_str().unwrap()})
    );
}

#[test]
fn strict_fake_rejects_unknown_and_null_params() {
    let (_mesh, _dir, a) = mesh();
    let bad = a.call("v1.pair.start", json!({"mode":"invite","ttl":null}));
    assert!(matches!(bad, Err(RpcError::Rpc { code: -32602, .. })));
    let unknown = a.call("v1.config.replace", json!({}));
    assert!(matches!(unknown, Err(RpcError::Rpc { code: -32601, .. })));
}

#[test]
fn events_open_over_tcp_receives_peer_events() {
    let (mesh, _dir, a) = mesh();
    let port = a.serve_tcp();
    let info = DaemonInfo {
        v: 1,
        control_address: "test".into(),
        device_id: A.into(),
    };
    let connector = TestConnector { port };
    let types = lapis_p2p::group::EVENT_TYPES;
    let (client, rx) = events::open(&info, &connector, &types, Duration::from_secs(5)).unwrap();
    assert!(api::peers_list(&client).unwrap().is_empty());

    mesh.trust(A, B, "full");
    mesh.trust(B, A, "full");
    mesh.link(A, B, true);
    match rx.recv_timeout(Duration::from_secs(5)).unwrap() {
        DaemonInput::Event(e) => {
            assert_eq!(e.kind, "peer.connected");
            assert_eq!(e.peer().unwrap().device_id, B);
        }
        DaemonInput::Lost => panic!("lost"),
    }

    let wrong = DaemonInfo {
        device_id: B.into(),
        ..info
    };
    match events::open(&wrong, &connector, &types, Duration::from_secs(5)) {
        Err(RpcError::Unavailable(m)) => assert!(m.contains("different device"), "{m}"),
        Err(e) => panic!("{e:?}"),
        Ok(_) => panic!("opened the wrong device"),
    }
}

#[test]
fn rpc_errors_map_into_group_codes() {
    let (_mesh, _dir, a) = mesh();
    let code = |e: RpcError| GroupError::from(e).code;
    let unknown_code = a.call("v1.pair.accept", json!({"code":"lapis://pair?v=1&id=nope"}));
    assert_eq!(code(unknown_code.unwrap_err()), GroupErrorCode::PairFailed);
    let bad_role = a.call("v1.peer.role", json!({"peer":B,"role":"owner"}));
    assert_eq!(code(bad_role.unwrap_err()), GroupErrorCode::DaemonError);
    assert_eq!(
        code(RpcError::Unavailable("gone".into())),
        GroupErrorCode::DaemonUnavailable
    );
}
