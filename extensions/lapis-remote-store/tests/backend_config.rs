//! Config parsing and operator building. Builders do no I/O, so nothing here connects.

use lapis_remote_store::backend::{build_operator, load_secrets, BackendSecrets};
use lapis_remote_store::secrets::{CLIENT_SECRET, REFRESH_TOKEN, S3_SECRET_KEY, WEBDAV_PASSWORD};
use lapis_remote_store::{BackendConfig, ErrorCode, MemorySecretStore, RemoteConfig, SecretStore};

fn all_secrets() -> BackendSecrets {
    BackendSecrets {
        s3_secret_key: Some("s3-dummy".into()),
        webdav_password: Some("dav-dummy".into()),
        refresh_token: Some("refresh-dummy".into()),
        client_secret: Some("client-dummy".into()),
    }
}

fn s3(bucket: &str, region: &str, endpoint: Option<&str>) -> BackendConfig {
    BackendConfig::S3 {
        bucket: bucket.into(),
        region: region.into(),
        endpoint: endpoint.map(Into::into),
        root: None,
        virtual_host_style: false,
        access_key_id: "AKIDUMMY".into(),
    }
}

fn webdav(endpoint: &str) -> BackendConfig {
    BackendConfig::Webdav {
        endpoint: endpoint.into(),
        username: "me".into(),
        root: None,
    }
}

fn code(cfg: &BackendConfig, s: &BackendSecrets) -> ErrorCode {
    build_operator(cfg, s).unwrap_err().code
}

#[test]
fn every_backend_builds_offline() {
    let dir = tempfile::tempdir().unwrap();
    let fs_root = dir.path().to_string_lossy().into_owned();
    let cases = [
        (
            s3("bucket", "us-east-1", Some("http://127.0.0.1:9000")),
            "s3",
        ),
        (
            BackendConfig::Gdrive {
                root: None,
                client_id: "id".into(),
            },
            "gdrive",
        ),
        (
            BackendConfig::Onedrive {
                root: None,
                client_id: "id".into(),
            },
            "onedrive",
        ),
        (
            BackendConfig::Dropbox {
                root: None,
                client_id: "id".into(),
            },
            "dropbox",
        ),
        (webdav("https://dav.example.com/files"), "webdav"),
        (BackendConfig::Fs { root: fs_root }, "fs"),
        (BackendConfig::Memory, "memory"),
    ];
    for (cfg, scheme) in cases {
        let op = build_operator(&cfg, &all_secrets()).unwrap();
        assert_eq!(op.info().scheme(), scheme);
        assert_eq!(cfg.kind(), scheme);
    }
    let gdrive = BackendConfig::Gdrive {
        root: None,
        client_id: "id".into(),
    };
    let root = build_operator(&gdrive, &all_secrets())
        .unwrap()
        .info()
        .root();
    assert!(root.starts_with("/Lapis"), "{root}");
    let onedrive = BackendConfig::Onedrive {
        root: None,
        client_id: "id".into(),
    };
    let root = build_operator(&onedrive, &all_secrets())
        .unwrap()
        .info()
        .root();
    assert!(root.starts_with("/Apps/Lapis"), "{root}");
}

#[test]
fn s3_failures() {
    let s = all_secrets();
    assert_eq!(code(&s3("", "auto", None), &s), ErrorCode::Config);
    assert_eq!(code(&s3("b", "", None), &s), ErrorCode::Config);
    assert_eq!(
        code(&s3("b", "auto", Some("not a url")), &s),
        ErrorCode::Config
    );
    let no_secret = BackendSecrets {
        s3_secret_key: None,
        ..all_secrets()
    };
    assert_eq!(code(&s3("b", "auto", None), &no_secret), ErrorCode::Config);
}

#[test]
fn drive_failures() {
    let no_refresh = BackendSecrets {
        refresh_token: None,
        ..all_secrets()
    };
    let no_client_secret = BackendSecrets {
        client_secret: None,
        ..all_secrets()
    };
    let gdrive = BackendConfig::Gdrive {
        root: None,
        client_id: "id".into(),
    };
    let dropbox = BackendConfig::Dropbox {
        root: None,
        client_id: "id".into(),
    };
    for cfg in [&gdrive, &dropbox] {
        assert_eq!(code(cfg, &no_refresh), ErrorCode::AuthRequired);
        assert_eq!(code(cfg, &no_client_secret), ErrorCode::Config);
    }
    let onedrive = BackendConfig::Onedrive {
        root: None,
        client_id: "id".into(),
    };
    assert!(build_operator(&onedrive, &no_client_secret).is_ok());
    assert_eq!(code(&onedrive, &no_refresh), ErrorCode::AuthRequired);
    let empty_id = BackendConfig::Gdrive {
        root: None,
        client_id: String::new(),
    };
    assert_eq!(code(&empty_id, &all_secrets()), ErrorCode::Config);
}

#[test]
fn webdav_and_root_failures() {
    let s = all_secrets();
    assert_eq!(code(&webdav(""), &s), ErrorCode::Config);
    assert_eq!(
        code(&webdav("http://example.com/dav"), &s),
        ErrorCode::Config
    );
    assert!(build_operator(&webdav("http://127.0.0.1:8080"), &s).is_ok());
    assert!(build_operator(&webdav("http://localhost:8080"), &s).is_ok());
    let no_pw = BackendSecrets {
        webdav_password: None,
        ..all_secrets()
    };
    assert_eq!(
        code(&webdav("https://dav.example.com"), &no_pw),
        ErrorCode::Config
    );
    let dotdot = BackendConfig::Dropbox {
        root: Some("/a/../b".into()),
        client_id: "id".into(),
    };
    assert_eq!(code(&dotdot, &s), ErrorCode::Config);
    let fs_dotdot = BackendConfig::Fs {
        root: "C:\\data\\..\\x".into(),
    };
    assert_eq!(code(&fs_dotdot, &s), ErrorCode::Config);
}

/// The `json` blocks of the reference README that are whole remote configs.
#[test]
fn documented_examples_parse() {
    let readme = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/reference/lapis-remote-store/README.md"
    );
    let text = std::fs::read_to_string(readme).unwrap();
    let mut blocks = Vec::new();
    let mut current: Option<String> = None;
    for line in text.lines() {
        match (&mut current, line.trim()) {
            (None, "```json") => current = Some(String::new()),
            (Some(block), "```") => {
                blocks.push(std::mem::take(block));
                current = None;
            }
            (Some(block), _) => {
                block.push_str(line);
                block.push('\n');
            }
            _ => {}
        }
    }
    let configs: Vec<RemoteConfig> = blocks
        .iter()
        .filter(|b| b.contains("\"remoteId\""))
        .map(|b| serde_json::from_str(b).unwrap_or_else(|e| panic!("{e}: {b}")))
        .collect();
    let kinds: Vec<&str> = configs.iter().map(|c| c.backend.kind()).collect();
    assert_eq!(
        kinds,
        ["s3", "s3", "s3", "gdrive", "onedrive", "dropbox", "webdav", "fs"]
    );
    for c in &configs {
        c.backend.validate().unwrap();
    }
    let unknown = r#"{"remoteId":"r","backend":{"type":"ftp"}}"#;
    assert!(serde_json::from_str::<RemoteConfig>(unknown).is_err());
}

#[test]
fn load_secrets_reads_only_required_names() {
    let store = MemorySecretStore::default();
    store.set("r1", REFRESH_TOKEN, "rt").unwrap();
    store.set("r1", CLIENT_SECRET, "cs").unwrap();
    store.set("r1", S3_SECRET_KEY, "unrelated").unwrap();
    store.set("r1", WEBDAV_PASSWORD, "unrelated").unwrap();
    let cfg = BackendConfig::Onedrive {
        root: None,
        client_id: "id".into(),
    };
    let s = load_secrets(&store, "r1", &cfg).unwrap();
    assert_eq!(s.refresh_token.as_deref(), Some("rt"));
    assert_eq!(s.client_secret, None);
    assert_eq!(s.s3_secret_key, None);
    assert_eq!(s.webdav_password, None);
    let cfg = BackendConfig::Gdrive {
        root: None,
        client_id: "id".into(),
    };
    let s = load_secrets(&store, "r1", &cfg).unwrap();
    assert_eq!(s.client_secret.as_deref(), Some("cs"));
}

#[test]
fn debug_hides_secret_values() {
    let text = format!("{:?}", all_secrets());
    for secret in ["s3-dummy", "dav-dummy", "refresh-dummy", "client-dummy"] {
        assert!(!text.contains(secret), "{text}");
    }
    assert!(text.contains("<set>"));
}
