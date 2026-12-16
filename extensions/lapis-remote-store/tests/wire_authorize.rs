//! An `authorize` flow that ends after a `configure` replaced the instance: the instance
//! current at the end is rebuilt with the new token, so `status` agrees with `authorized`.

mod support;

use serde_json::{json, Value};
use support::wire::{browser, Wire, RID};

fn gdrive_clients() -> Value {
    json!({"gdrive": {"clientId": "fixture-client.apps.example", "clientSecret": "fixture-client-secret"}})
}

fn configure_params() -> Value {
    json!({"remoteId": RID, "config": {"backend": "gdrive"}, "secrets": {},
        "oauthClients": gdrive_clients()})
}

#[tokio::test]
async fn a_sign_in_that_ends_after_a_reconfigure_rebuilds_the_current_instance() {
    let mut w = Wire::start();
    w.init(json!({})).await;
    assert_eq!(w.ok("configure", configure_params()).await, json!({}));
    let started = w.ok("authorize", json!({"remoteId": RID})).await;
    let auth_url = started["authUrl"].as_str().unwrap().to_owned();
    assert_eq!(w.ok("configure", configure_params()).await, json!({}));
    let before = w.ok("status", json!({"remoteId": RID})).await;
    assert_eq!(before["state"], "authRequired", "{before}");

    browser(&auth_url, "code=fixture-code").await;
    let done = w.notification("authorized").await;
    assert_eq!(done["params"]["ok"], true, "{done}");
    assert_eq!(done["params"]["remoteId"], RID, "{done}");

    let after = w.ok("status", json!({"remoteId": RID})).await;
    assert_ne!(after["state"], "authRequired", "{after}");
    assert!(w.secrets.contains(&format!("{RID}/refresh-token")));
    let logs = w.log_text();
    assert!(
        !logs.contains("fixture-code") && !logs.contains("fake-refresh"),
        "{logs}"
    );
}
