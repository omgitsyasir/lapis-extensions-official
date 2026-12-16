//! Host params: `initialize.hostParams`, `hostParamsChanged` and top-level `oauthClients` in
//! configure/authorize, and their precedence. Nothing here signs in or leaves the machine.

mod support;

use serde_json::{json, Value};
use support::wire::{Wire, RID};

fn clients(id: &str) -> Value {
    json!({"gdrive": {"clientId": id, "clientSecret": "host-secret-value"}})
}

async fn status(w: &mut Wire) -> Value {
    w.ok("status", json!({"remoteId": RID})).await
}

async fn configure_with(w: &mut Wire, config: Value, extra: Option<Value>) {
    let mut params = json!({"remoteId": RID, "config": config, "secrets": {}});
    if let Some(c) = extra {
        params["oauthClients"] = c;
    }
    assert_eq!(w.ok("configure", params).await, json!({}));
}

fn assert_no_secrets(w: &Wire) {
    let logs = w.log_text();
    for secret in [
        "host-client-id",
        "host-secret-value",
        "call-client",
        "user-client",
        "user-secret",
    ] {
        assert!(!logs.contains(secret), "{secret} in {logs}");
    }
}

#[tokio::test]
async fn initialize_host_params_supply_the_client() {
    let mut w = Wire::start();
    w.init(json!({"oauthClients": clients("host-client-id")}))
        .await;
    configure_with(&mut w, json!({"backend": "gdrive"}), None).await;
    let st = status(&mut w).await;
    assert_eq!(
        (&st["state"], &st["code"], &st["action"]),
        (
            &json!("authRequired"),
            &json!("remote.auth-required"),
            &json!("authorize")
        )
    );
    assert_no_secrets(&w);
}

#[tokio::test]
async fn host_params_changed_applies_from_the_next_configure() {
    let mut w = Wire::start();
    w.init(json!({"oauthClients": clients("host-client-id")}))
        .await;
    configure_with(&mut w, json!({"backend": "gdrive"}), None).await;
    w.notify("hostParamsChanged", json!({"hostParams": {}}))
        .await;
    // Held copy changed, the instance did not (no rebuild before configure).
    assert_eq!(status(&mut w).await["state"], "authRequired");
    configure_with(&mut w, json!({"backend": "gdrive"}), None).await;
    let st = status(&mut w).await;
    assert_eq!(
        (&st["state"], &st["code"], &st["action"]),
        (
            &json!("error"),
            &json!("remote.oauth-client-missing"),
            &json!("editConfig")
        )
    );
    let code = w.err_code("authorize", json!({"remoteId": RID})).await;
    assert_eq!(code, "remote.oauth-client-missing");
    // serve keeps going after every hostParamsChanged.
    w.notify(
        "hostParamsChanged",
        json!({"hostParams": {"oauthClients": clients("host-client-id")}}),
    )
    .await;
    configure_with(&mut w, json!({"backend": "gdrive"}), None).await;
    assert_eq!(status(&mut w).await["state"], "authRequired");
    assert_no_secrets(&w);
}

#[tokio::test]
async fn call_params_win_over_host_params_and_the_user_override_wins_over_both() {
    let mut w = Wire::start();
    w.init(json!({})).await;
    configure_with(
        &mut w,
        json!({"backend": "gdrive"}),
        Some(clients("call-client")),
    )
    .await;
    assert_eq!(status(&mut w).await["state"], "authRequired");
    let r = w.ok("authorize", json!({"remoteId": RID})).await;
    let url = r["authUrl"].as_str().unwrap().to_owned();
    assert!(url.contains("client_id=call-client"), "{url}");
    // The user's clientId (with its engine-held secret) beats the call's client.
    let params = json!({"remoteId": RID, "config": {"backend": "gdrive", "clientId": "user-client"},
        "secrets": {"/clientSecret": "user-secret"}, "oauthClients": clients("call-client")});
    w.ok("configure", params).await;
    let r = w.ok("authorize", json!({"remoteId": RID})).await;
    let url = r["authUrl"].as_str().unwrap().to_owned();
    assert!(url.contains("client_id=user-client"), "{url}");
    // A top-level oauthClients in authorize wins for that call.
    configure_with(&mut w, json!({"backend": "gdrive"}), None).await;
    let r = w
        .ok(
            "authorize",
            json!({"remoteId": RID, "oauthClients": clients("other-call-client")}),
        )
        .await;
    assert!(r["authUrl"]
        .as_str()
        .unwrap()
        .contains("client_id=other-call-client"));
    w.shutdown().await;
    assert_no_secrets(&w);
}

#[tokio::test]
async fn malformed_oauth_clients_read_as_absent() {
    let mut w = Wire::start();
    w.init(json!({"oauthClients": "host-secret-value"})).await;
    configure_with(&mut w, json!({"backend": "gdrive"}), None).await;
    let st = status(&mut w).await;
    assert_eq!(st["code"], "remote.oauth-client-missing");
    // A malformed entry for this provider is ignored too.
    w.notify(
        "hostParamsChanged",
        json!({"hostParams": {"oauthClients": {"gdrive": {"clientId": 5}}}}),
    )
    .await;
    configure_with(&mut w, json!({"backend": "gdrive"}), None).await;
    assert_eq!(status(&mut w).await["code"], "remote.oauth-client-missing");
    assert!(w.log_text().contains("malformed"));
    assert_no_secrets(&w);
}

#[tokio::test]
async fn authorize_needs_an_oauth_backend_and_an_instance() {
    let mut w = Wire::start();
    w.ready_fs("none").await;
    let code = w.err_code("authorize", json!({"remoteId": RID})).await;
    assert_eq!(code, "remote.bad-request");
    let other = json!({"remoteId": "aaaa0000-0000-4000-8000-000000000009"});
    assert_eq!(
        w.err_code("authorize", other).await,
        "remote.unknown-instance"
    );
}
