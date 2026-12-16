//! Core's Remote fixtures (v0.1.0-beta.9, vendored in fixtures/core/sidecar) for the set-up
//! methods, replayed against the wire in process. Adaptations: see support/fixture.rs.

mod support;

use serde_json::{json, Value};
use support::fixture::{load, steps, Adapt, Replay};
use support::wire::{Wire, RID};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

fn lenient(pointers: &[&'static str]) -> Adapt {
    Adapt {
        lenient: pointers.to_vec(),
        ..Adapt::default()
    }
}

fn gdrive_clients() -> Value {
    json!({"gdrive": {"clientId": "fixture-client.apps.example", "clientSecret": "fixture-client-secret"}})
}

#[tokio::test]
async fn initialize_ok() {
    let mut w = Wire::start();
    Replay::new("initialize/ok", Adapt::default())
        .run(&mut w)
        .await;
}

#[tokio::test]
async fn initialize_host_params_are_never_logged() {
    let mut w = Wire::start();
    Replay::new("initialize/host-params", Adapt::default())
        .run(&mut w)
        .await;
    let logs = w.log_text();
    for value in ["abc", "def", "ghi"] {
        assert!(!logs.contains(value), "{logs}");
    }
}

#[tokio::test]
async fn initialize_protocol_mismatch_shape() {
    // Host behaviour: core kills a sidecar answering 2. This sidecar answers 1.
    let fixture = steps(&load("initialize/protocol-mismatch"));
    assert_eq!(fixture[1]["expect"]["result"]["protocolVersion"], 2);
    let mut w = Wire::start();
    w.send(&fixture[0]["send"]).await;
    let got = w.response(&json!(1)).await;
    assert_eq!(got["result"], json!({"protocolVersion": 1}));
}

#[tokio::test]
async fn configure_ok() {
    let mut w = Wire::start();
    let root = w.fs_root("remote");
    let config = json!({"backend": "fs", "root": root, "encryption": "none"});
    Replay::new(
        "configure/ok",
        Adapt {
            config: Some(config),
            ..Adapt::default()
        },
    )
    .run(&mut w)
    .await;
    assert_eq!(
        w.ok("status", json!({"remoteId": RID})).await["state"],
        "ok"
    );
}

#[tokio::test]
async fn configure_host_params() {
    let mut w = Wire::start();
    Replay::new(
        "configure/host-params",
        Adapt {
            config: Some(json!({"backend": "gdrive"})),
            ..Adapt::default()
        },
    )
    .run(&mut w)
    .await;
    // providerA/providerB are not providers of this store: no client for gdrive.
    let st = w.ok("status", json!({"remoteId": RID})).await;
    assert_eq!(st["code"], "remote.oauth-client-missing");
    let logs = w.log_text();
    assert!(!logs.contains("xyz") && !logs.contains("ghi"), "{logs}");
}

#[tokio::test]
async fn configure_invalid_config() {
    let mut w = Wire::start();
    let config = json!({"backend": "s3", "bucket": "", "region": "r", "accessKeyId": "k"});
    Replay::new(
        "configure/invalid-config",
        Adapt {
            config: Some(config),
            ..Adapt::default()
        },
    )
    .run(&mut w)
    .await;
    assert_eq!(
        w.err_code("status", json!({"remoteId": RID})).await,
        "remote.unknown-instance"
    );
}

#[tokio::test]
async fn forget_ok_deletes_the_sidecar_secrets() {
    let mut w = Wire::start();
    w.init(json!({"oauthClients": gdrive_clients()})).await;
    w.configure(json!({"backend": "gdrive"})).await;
    use lapis_remote_store::SecretStore as _;
    w.secrets.set(RID, "refresh-token", "t").unwrap();
    w.secrets.set(RID, "key", "k").unwrap();
    Replay::new("forget/ok", Adapt::default()).run(&mut w).await;
    assert!(w.secrets.is_empty());
    assert_eq!(
        w.err_code("status", json!({"remoteId": RID})).await,
        "remote.unknown-instance"
    );
}

/// Plays the browser: opens the redirect URI of `auth_url` with `query` (plus the state).
async fn browser(auth_url: &str, query: &str) {
    let url = url::Url::parse(auth_url).unwrap();
    let get = |k: &str| {
        url.query_pairs()
            .find(|(n, _)| n == k)
            .map(|(_, v)| v.into_owned())
            .unwrap()
    };
    let redirect = url::Url::parse(&get("redirect_uri")).unwrap();
    assert_eq!(redirect.host_str(), Some("127.0.0.1"));
    let addr = format!("127.0.0.1:{}", redirect.port().unwrap());
    let mut s = tokio::net::TcpStream::connect(addr).await.unwrap();
    let state = get("state");
    let head = format!("GET /callback?{query}&state={state} HTTP/1.1\r\nHost: x\r\n\r\n");
    s.write_all(head.as_bytes()).await.unwrap();
    let mut body = String::new();
    let _ = s.read_to_string(&mut body).await;
    assert!(body.starts_with("HTTP/1.1 200"), "{body}");
}

async fn authorize_wire() -> Wire {
    let mut w = Wire::start();
    w.init(json!({})).await;
    let r = w
        .call(
            "configure",
            json!({"remoteId": RID, "config": {"backend": "gdrive"}, "secrets": {},
                "oauthClients": gdrive_clients()}),
        )
        .await;
    assert_eq!(r["result"], json!({}));
    w
}

#[tokio::test]
async fn authorize_ok() {
    let mut w = authorize_wire().await;
    let mut replay = Replay::new("authorize/ok", lenient(&["/authUrl"]));
    replay.run_to(&mut w, 2).await;
    let auth_url = replay.last["result"]["authUrl"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        auth_url.starts_with("https://accounts.google.com/"),
        "{auth_url}"
    );
    browser(&auth_url, "code=fixture-code").await;
    replay.run(&mut w).await;
    assert!(w.secrets.contains(&format!("{RID}/refresh-token")));
    assert!(w.secrets.contains(&format!("{RID}/oauth-client-id")));
    let forms = w.http.forms.lock().unwrap().clone();
    let form = &forms[0];
    let has = |k: &str| form.iter().any(|(n, _)| n == k);
    assert!(has("code_verifier") && has("client_secret"), "{form:?}");
    assert!(form.contains(&("code".to_owned(), "fixture-code".to_owned())));
    let st = w.ok("status", json!({"remoteId": RID})).await;
    assert_ne!(st["state"], "authRequired", "{st}");
    let logs = w.log_text();
    assert!(
        !logs.contains("fixture-code") && !logs.contains("fake-refresh"),
        "{logs}"
    );
}

#[tokio::test]
async fn authorize_denied() {
    let mut w = authorize_wire().await;
    let mut replay = Replay::new("authorize/denied", lenient(&["/authUrl", "/message"]));
    replay.run_to(&mut w, 2).await;
    let auth_url = replay.last["result"]["authUrl"]
        .as_str()
        .unwrap()
        .to_owned();
    browser(&auth_url, "error=access_denied").await;
    replay.run(&mut w).await;
    assert!(!w.secrets.contains(&format!("{RID}/refresh-token")));
    assert!(w.http.forms.lock().unwrap().is_empty());
}

#[tokio::test]
async fn test_ok() {
    let mut w = Wire::start();
    let root = w.ready_fs("none").await;
    let mut replay = Replay::new("test/ok", lenient(&["/message"]));
    replay.run_to(&mut w, 2).await;
    // Make the folder unusable: a file where the folder was.
    std::fs::remove_dir_all(&root).unwrap();
    std::fs::write(&root, b"not a folder").unwrap();
    replay.run(&mut w).await;
}

#[tokio::test]
async fn unlock_ok() {
    let mut w = Wire::start();
    w.ready_fs("xchacha20poly1305-argon2id").await;
    let create = json!({"remoteId": RID, "passphrase": "fixture passphrase", "create": true});
    assert_eq!(w.ok("unlock", create).await, json!({}));
    w.ok("lock", json!({"remoteId": RID})).await;
    Replay::new("unlock/ok", Adapt::default()).run(&mut w).await;
    assert_eq!(
        w.ok("status", json!({"remoteId": RID})).await,
        json!({"state": "ok"})
    );
}

#[tokio::test]
async fn unlock_not_initialized() {
    let mut w = Wire::start();
    w.ready_fs("xchacha20poly1305-argon2id").await;
    Replay::new("unlock/not-initialized", Adapt::default())
        .run(&mut w)
        .await;
}

#[tokio::test]
async fn lock_ok() {
    let mut w = Wire::start();
    w.ready_fs("xchacha20poly1305-argon2id").await;
    let create = json!({"remoteId": RID, "passphrase": "fixture passphrase", "create": true});
    w.ok("unlock", create).await;
    Replay::new("lock/ok", Adapt::default()).run(&mut w).await;
    let st = w.ok("status", json!({"remoteId": RID})).await;
    assert_eq!(
        (&st["state"], &st["action"]),
        (&json!("locked"), &json!("unlock"))
    );
}

#[tokio::test]
async fn status_ok() {
    let mut w = Wire::start();
    w.init(json!({})).await;
    let root = w.fs_root("remote");
    w.configure(json!({"backend": "fs", "root": root, "encryption": "none"}))
        .await;
    let optional = vec!["/usedBytes", "/quotaBytes", "/detail"];
    let adapt = Adapt {
        lenient: optional.clone(),
        optional,
        ..Adapt::default()
    };
    Replay::new("status/ok", adapt).run(&mut w).await;
}

#[tokio::test]
async fn status_auth_required() {
    let mut w = Wire::start();
    w.init(json!({"oauthClients": gdrive_clients()})).await;
    w.configure(json!({"backend": "gdrive"})).await;
    Replay::new("status/auth-required", lenient(&["/message"]))
        .run(&mut w)
        .await;
}

#[tokio::test]
async fn shutdown_ok() {
    let mut w = Wire::start();
    w.init(json!({})).await;
    Replay::new("shutdown/ok", Adapt::default())
        .run(&mut w)
        .await;
}
