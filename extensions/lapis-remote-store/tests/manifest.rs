//! The per-platform manifest templates, checked with lapis-core's own types (lapis-domain at
//! the pinned tag) and against the wire's config parser.

use lapis_domain::{
    check_config_schema, secret_pointers, validate_config, ExtensionFile, ExtensionKind,
    ExtensionManifest, SCHEMA_VERSION,
};
use lapis_remote_store::wire::config::{config_problems, BACKENDS, SECRET_POINTERS};
use lapis_remote_store::Limits;
use serde_json::{json, Value};

const WINDOWS: &str = include_str!("../lapis-extension.windows.json");
const LINUX: &str = include_str!("../lapis-extension.linux.json");

fn parsed(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

fn instance_schema() -> Value {
    parsed(WINDOWS)["remote"]["instanceSchema"].clone()
}

#[test]
fn templates_are_exact() {
    for (platform, entry, text) in [
        ("windows", "bin/lapis-remote-store.exe", WINDOWS),
        ("linux", "bin/lapis-remote-store", LINUX),
    ] {
        let want = json!({
            "schemaVersion": 2,
            "id": "lapis-remote-store",
            "version": env!("CARGO_PKG_VERSION"),
            "kind": "Remote",
            "displayName": "Cloud remote store",
            "provides": ["remote:store"],
            "permissions": ["network"],
            "platforms": [platform],
            "entryPoints": [entry],
            "remote": {
                "protocol": 1,
                "maxBlobBytes": 268435456,
                "instanceSchema": instance_schema(),
            },
        });
        assert_eq!(parsed(text), want, "{platform}");
        for member in ["files", "publisherKey", "signature", "configSchema"] {
            assert!(parsed(text).get(member).is_none(), "{member}");
        }
        let remote = &parsed(text)["remote"];
        assert!(remote.get("datasets").is_none() && remote.get("maxInstances").is_none());
    }
    assert_eq!(parsed(LINUX)["remote"], parsed(WINDOWS)["remote"]);
}

/// Read the way a beta.11 host reads the packed manifest, with the `files` that
/// `lapis-extpack` adds stood in by one entry per entry point.
#[test]
fn the_host_reads_the_templates() {
    for (platform, text) in [("windows", WINDOWS), ("linux", LINUX)] {
        let mut m = ExtensionManifest::from_json(text.as_bytes()).unwrap();
        assert_eq!(m.schema_version, SCHEMA_VERSION);
        assert_eq!(m.kind, ExtensionKind::Remote);
        assert_eq!(m.platforms, [platform]);
        m.files = m
            .entry_points
            .iter()
            .map(|p| ExtensionFile {
                path: p.clone(),
                size: 0,
                blake3: "0".repeat(64),
            })
            .collect();
        m.validate().unwrap();
        let remote = m.remote.as_ref().unwrap();
        assert_eq!(remote.blob_limit(), Limits::default().max_blob_bytes);
    }
}

#[test]
fn instance_schema_is_core_compatible_and_matches_the_wire() {
    let schema = instance_schema();
    check_config_schema(&schema).unwrap();
    let mut pointers = secret_pointers(&schema);
    pointers.sort();
    assert_eq!(pointers, SECRET_POINTERS);
    assert_eq!(schema["properties"]["backend"]["enum"], json!(BACKENDS));
    assert_eq!(schema["properties"].as_object().unwrap().len(), 13);
}

#[test]
fn one_example_per_backend_is_valid_for_core_and_the_wire() {
    let schema = instance_schema();
    let examples = [
        json!({"backend": "s3", "bucket": "lapis", "region": "auto", "accessKeyId": "AKIDEXAMPLE",
            "endpoint": "https://account.r2.example.com", "virtualHostStyle": false}),
        json!({"backend": "gdrive"}),
        json!({"backend": "onedrive", "root": "/Apps/Lapis"}),
        json!({"backend": "dropbox", "clientId": "my-own-app-key"}),
        json!({"backend": "webdav", "endpoint": "https://dav.example.com/remote.php/dav",
            "username": "me", "encryption": "none"}),
        json!({"backend": "fs", "root": "/mnt/nas/lapis"}),
    ];
    for example in &examples {
        assert!(validate_config(&schema, example).is_empty(), "{example}");
        assert!(config_problems(example).is_empty(), "{example}");
    }
    assert!(!validate_config(&schema, &json!({"backend": "memory"})).is_empty());
    assert_eq!(config_problems(&json!({"backend": "memory"})), ["/backend"]);
}

#[test]
fn ids_and_provides_are_valid() {
    for text in [WINDOWS, LINUX] {
        let m = parsed(text);
        for member in ["id", "version"] {
            let name = m[member].as_str().unwrap();
            assert!(!name.is_empty() && name.len() <= 64);
            assert!(name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "._-+".contains(c)));
        }
        for p in m["provides"].as_array().unwrap() {
            let rest = p.as_str().unwrap().strip_prefix("remote:").unwrap();
            assert!((1..=64).contains(&rest.len()));
            assert!(rest
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b)));
        }
    }
}
