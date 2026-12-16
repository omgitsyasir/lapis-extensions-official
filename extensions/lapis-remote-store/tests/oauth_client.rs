//! Host-supplied OAuth clients (D10): parsing, validation, resolution and the operator
//! checks that use them. Offline; the ids and secrets below are dummies.

use std::sync::Arc;

use lapis_remote_store::backend::{build_operator, resolve_and_build, BackendSecrets};
use lapis_remote_store::oauth::{
    authorization_request_for, resolve_client, ClientSource, HostOauthClient, HostOauthClients,
    Provider, ResolvedClient,
};
use lapis_remote_store::{
    BackendConfig, ErrorCode, MemorySecretStore, RemoteConfig, SecretStore, Store,
};

fn entry(id: &str, secret: Option<&str>) -> HostOauthClient {
    HostOauthClient {
        client_id: id.into(),
        client_secret: secret.map(Into::into),
    }
}

fn only_gdrive(e: HostOauthClient) -> HostOauthClients {
    HostOauthClients {
        gdrive: Some(e),
        ..HostOauthClients::default()
    }
}

fn drive(kind: &str, client_id: Option<&str>) -> BackendConfig {
    let client_id = client_id.map(Into::into);
    match kind {
        "gdrive" => BackendConfig::Gdrive {
            root: None,
            client_id,
        },
        "onedrive" => BackendConfig::Onedrive {
            root: None,
            client_id,
        },
        _ => BackendConfig::Dropbox {
            root: None,
            client_id,
        },
    }
}

fn resolved(provider: Provider, secret: Option<&str>) -> ResolvedClient {
    ResolvedClient {
        provider,
        client_id: "host-id".into(),
        client_secret: secret.map(Into::into),
        source: ClientSource::Host,
    }
}

fn secrets(stored_id: Option<&str>) -> BackendSecrets {
    BackendSecrets {
        refresh_token: Some("rt-dummy".into()),
        oauth_client_id: stored_id.map(Into::into),
        ..BackendSecrets::default()
    }
}

#[test]
fn map_json_round_trip_and_unknown_keys() {
    let text = r#"{"gdrive":{"clientId":"abc","clientSecret":"shh"},"dropbox":{"clientId":"d"}}"#;
    let h: HostOauthClients = serde_json::from_str(text).unwrap();
    assert_eq!(h.gdrive, Some(entry("abc", Some("shh"))));
    assert_eq!(h.onedrive, None);
    assert_eq!(h.get(Provider::Dropbox), Some(&entry("d", None)));
    assert_eq!(h.get(Provider::Microsoft), None);
    let back: serde_json::Value = serde_json::to_value(&h).unwrap();
    assert_eq!(
        back,
        serde_json::from_str::<serde_json::Value>(text).unwrap()
    );
    assert_eq!(
        serde_json::to_string(&HostOauthClients::default()).unwrap(),
        "{}"
    );
    // Unknown provider keys and unknown inner fields are ignored.
    let extra = r#"{"box":{"clientId":"x"},"onedrive":{"clientId":"o","tenant":"common"}}"#;
    let h: HostOauthClients = serde_json::from_str(extra).unwrap();
    assert_eq!(
        h,
        HostOauthClients {
            onedrive: Some(entry("o", None)),
            ..HostOauthClients::default()
        }
    );
    assert!(serde_json::from_str::<HostOauthClients>(r#"{"gdrive":{}}"#).is_err());
    for p in [Provider::Google, Provider::Microsoft, Provider::Dropbox] {
        assert_eq!(serde_json::to_value(p).unwrap(), p.as_str());
    }
}

#[test]
fn debug_never_shows_the_secret() {
    let h = only_gdrive(entry("abc", Some("very-secret-value")));
    let r = ResolvedClient {
        provider: Provider::Dropbox,
        client_id: "abc".into(),
        client_secret: Some("very-secret-value".into()),
        source: ClientSource::User,
    };
    for text in [format!("{h:?}"), format!("{r:?}")] {
        assert!(!text.contains("very-secret-value"), "{text}");
        assert!(text.contains("<set>"), "{text}");
    }
    let s = BackendSecrets {
        client_secret: Some("very-secret-value".into()),
        ..secrets(Some("abc"))
    };
    assert!(!format!("{s:?}").contains("very-secret-value"));
}

#[test]
fn host_entry_validation() {
    assert!(entry("abc", Some("shh")).validate().is_ok());
    assert!(entry(&"x".repeat(256), None).validate().is_ok());
    let bad = [
        entry("", None),
        entry("   ", None),
        entry("a b", None),
        entry("a\tb", None),
        entry(&"x".repeat(257), None),
        entry("abc", Some("  ")),
        entry("abc", Some(&"s".repeat(513))),
        entry("abc", Some("a\nb")),
    ];
    for e in bad {
        let err = e.validate().unwrap_err();
        assert_eq!(err.code, ErrorCode::BadRequest, "{e:?}");
        assert!(!err.message.contains("a b") && !err.message.contains("xxxx"));
        // Picked for a gdrive remote, the invalid entry is reported with the provider.
        let err = resolve_client(&drive("gdrive", None), None, &only_gdrive(e)).unwrap_err();
        assert_eq!(err.code, ErrorCode::BadRequest);
        assert!(err.message.starts_with("gdrive: "), "{}", err.message);
    }
}

#[test]
fn resolution_rules() {
    let hosts = HostOauthClients {
        gdrive: Some(entry("host-g", Some("host-secret"))),
        dropbox: Some(entry("host-d", None)),
        ..HostOauthClients::default()
    };
    // The user's override wins, with the user's secret, never the host's.
    let cfg = drive("gdrive", Some(" user-g "));
    let r = resolve_client(&cfg, Some("user-secret"), &hosts)
        .unwrap()
        .unwrap();
    assert_eq!(
        (r.client_id.as_str(), r.client_secret.as_deref(), r.source),
        ("user-g", Some("user-secret"), ClientSource::User)
    );
    for user_secret in [None, Some(" ")] {
        let r = resolve_client(&cfg, user_secret, &hosts).unwrap().unwrap();
        assert_eq!(r.client_secret, None);
    }
    // No or blank override: the host's client, with the host's secret.
    for cfg in [drive("gdrive", None), drive("gdrive", Some("  "))] {
        let r = resolve_client(&cfg, Some("user-secret"), &hosts)
            .unwrap()
            .unwrap();
        assert_eq!(
            (r.client_id.as_str(), r.client_secret.as_deref(), r.source),
            ("host-g", Some("host-secret"), ClientSource::Host)
        );
        assert_eq!(r.provider, Provider::Google);
    }
    // Only listed providers are served: a gdrive entry does not serve dropbox.
    let gdrive_only = only_gdrive(entry("host-g", Some("host-secret")));
    let err = resolve_client(&drive("dropbox", None), None, &gdrive_only).unwrap_err();
    assert_eq!(err.code, ErrorCode::OauthClientMissing);
    for kind in ["gdrive", "onedrive", "dropbox"] {
        let err =
            resolve_client(&drive(kind, None), None, &HostOauthClients::default()).unwrap_err();
        assert_eq!(err.code, ErrorCode::OauthClientMissing, "{kind}");
        assert!(err.message.contains(kind));
    }
    // An invalid entry for another provider is not this remote's problem.
    let mixed = HostOauthClients {
        onedrive: Some(entry("bad id", None)),
        dropbox: Some(entry("host-d", Some("d-secret"))),
        ..HostOauthClients::default()
    };
    let r = resolve_client(&drive("dropbox", None), None, &mixed)
        .unwrap()
        .unwrap();
    assert_eq!(r.client_id, "host-d");
    // Backends without OAuth need nothing.
    let fs = BackendConfig::Fs {
        root: "/tmp/x".into(),
    };
    for cfg in [BackendConfig::Memory, fs] {
        assert_eq!(
            resolve_client(&cfg, None, &HostOauthClients::default()).unwrap(),
            None
        );
    }
}

#[test]
fn operator_client_checks() {
    let code = |cfg: &BackendConfig, s: &BackendSecrets, c: &ResolvedClient| {
        build_operator(cfg, s, Some(c)).unwrap_err().code
    };
    for (kind, p) in [("gdrive", Provider::Google), ("dropbox", Provider::Dropbox)] {
        let cfg = drive(kind, None);
        assert_eq!(
            code(&cfg, &secrets(None), &resolved(p, None)),
            ErrorCode::Config
        );
    }
    let onedrive = drive("onedrive", None);
    let ms = resolved(Provider::Microsoft, None);
    assert!(build_operator(&onedrive, &secrets(None), Some(&ms)).is_ok());
    let g = drive("gdrive", None);
    let gc = resolved(Provider::Google, Some("host-secret"));
    assert_eq!(
        code(&g, &secrets(Some("other-id")), &gc),
        ErrorCode::AuthRequired
    );
    assert!(build_operator(&g, &secrets(Some("host-id")), Some(&gc)).is_ok());
    assert!(build_operator(&g, &secrets(None), Some(&gc)).is_ok());
    let wrong = resolved(Provider::Dropbox, Some("host-secret"));
    assert_eq!(code(&g, &secrets(None), &wrong), ErrorCode::BadRequest);
}

#[test]
fn resolve_and_build_for_every_drive() {
    let hosts = HostOauthClients {
        gdrive: Some(entry("host-id", Some("g-secret"))),
        onedrive: Some(entry("host-id", None)),
        dropbox: Some(entry("host-id", Some("d-secret"))),
    };
    for kind in ["gdrive", "onedrive", "dropbox"] {
        let op = resolve_and_build(&drive(kind, None), &secrets(Some("host-id")), &hosts).unwrap();
        assert_eq!(op.info().scheme(), kind);
    }
}

#[test]
fn store_without_any_client_fails_clearly() {
    let store = MemorySecretStore::default();
    store.set("r1", "refresh-token", "rt-dummy").unwrap();
    let secrets: Arc<dyn SecretStore> = Arc::new(store);
    let cfg = RemoteConfig {
        remote_id: "r1".into(),
        backend: drive("dropbox", None),
        encryption: Default::default(),
    };
    let err = Store::from_config(&cfg, secrets.clone())
        .err()
        .map(|e| e.code);
    assert_eq!(err, Some(ErrorCode::OauthClientMissing));
    let hosts = HostOauthClients {
        dropbox: Some(entry("host-id", Some("d-secret"))),
        ..HostOauthClients::default()
    };
    assert!(Store::from_config_with_clients(&cfg, secrets, &hosts).is_ok());
}

#[test]
fn google_authorization_uses_drive_file() {
    let c = resolved(Provider::Google, Some("host-secret"));
    let req = authorization_request_for(&c, "http://127.0.0.1:1/callback").unwrap();
    let pairs: Vec<(String, String)> = req
        .url
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    let get = |k: &str| pairs.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
    assert_eq!(
        get("scope"),
        Some("https://www.googleapis.com/auth/drive.file")
    );
    assert_eq!(get("client_id"), Some("host-id"));
    assert!(!req.url.as_str().contains("host-secret"));
}

#[test]
fn error_code_is_listed() {
    assert!(ErrorCode::ALL.contains(&ErrorCode::OauthClientMissing));
    assert_eq!(
        ErrorCode::OauthClientMissing.as_str(),
        "store.oauth-client-missing"
    );
    assert!(!ErrorCode::OauthClientMissing.retryable());
}
