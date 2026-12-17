//! The per-platform manifest templates, checked with lapis-core's own types (lapis-domain at
//! the pinned tag) and against the wire's config reader.

use lapis_domain::{
    check_config_schema, validate_config, ExtensionFile, ExtensionKind, ExtensionManifest,
    RemoteEncryption, SCHEMA_VERSION,
};
use lapis_p2p_sync::config::address_from;
use serde_json::{json, Value};

const WINDOWS: &str = include_str!("../lapis-extension.windows.json");
const LINUX: &str = include_str!("../lapis-extension.linux.json");

fn parsed(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

#[test]
fn templates_are_exact() {
    for (platform, entry, text) in [
        ("windows", "bin/lapis-p2p-sync.exe", WINDOWS),
        ("linux", "bin/lapis-p2p-sync", LINUX),
    ] {
        let m = parsed(text);
        let want = json!({
            "schemaVersion": 2,
            "id": "lapis-p2p-sync",
            "version": env!("CARGO_PKG_VERSION"),
            "kind": "Remote",
            "displayName": "My devices sync (lapis-p2p)",
            "provides": ["remote:p2p-group"],
            "permissions": ["network"],
            "platforms": [platform],
            "entryPoints": [entry],
            "configSchema": m["configSchema"].clone(),
            "remote": {
                "protocol": 1,
                "encryption": "endToEnd",
                "instanceSchema": {"type": "object", "properties": {}},
                "maxInstances": 1,
                "maxBlobBytes": 268435456,
            },
        });
        assert_eq!(m, want, "{platform}");
        assert!(m.get("files").is_none() && m.get("signature").is_none());
        let props = &m["configSchema"]["properties"];
        assert_eq!(props.as_object().unwrap().len(), 1);
        let address = &props["daemon"]["properties"]["controlAddress"];
        assert_eq!(
            (address["minLength"].clone(), address["maxLength"].clone()),
            (json!(1), json!(1024))
        );
    }
    assert_eq!(
        parsed(LINUX)["configSchema"],
        parsed(WINDOWS)["configSchema"]
    );
}

/// The packed manifest as a beta.11 host reads it, with the `files` that `lapis-extpack`
/// adds stood in by one entry per entry point.
fn packed(text: &str) -> ExtensionManifest {
    let mut m = ExtensionManifest::from_json(text.as_bytes()).unwrap();
    m.files = m
        .entry_points
        .iter()
        .map(|p| ExtensionFile {
            path: p.clone(),
            size: 0,
            blake3: "0".repeat(64),
        })
        .collect();
    m
}

#[test]
fn the_host_reads_the_templates() {
    for (platform, text) in [("windows", WINDOWS), ("linux", LINUX)] {
        let m = packed(text);
        assert_eq!(m.schema_version, SCHEMA_VERSION);
        assert_eq!(m.kind, ExtensionKind::Remote);
        assert_eq!(m.platforms, [platform]);
        m.validate().unwrap();
        let remote = m.remote.as_ref().unwrap();
        assert_eq!(remote.blob_limit(), 256 * 1024 * 1024);
        assert_eq!(remote.max_instances, Some(1));
        assert_eq!(remote.encryption, RemoteEncryption::EndToEnd);
        assert!(remote.datasets.is_none());
    }
}

/// `identity` comes with `endToEnd`; a manifest that also lists it is refused.
#[test]
fn private_dataset_lists_are_refused() {
    for text in [WINDOWS, LINUX] {
        let mut v = parsed(text);
        v["remote"]["datasets"] = json!(["identity"]);
        let error = packed(&v.to_string()).validate().unwrap_err().to_string();
        assert!(error.contains("remote.datasets can't list"), "{error}");
    }
}

#[test]
fn schema_version_1_is_refused() {
    let mut v = parsed(WINDOWS);
    v["schemaVersion"] = json!(1);
    let text = v.to_string();
    let refused = match ExtensionManifest::from_json(text.as_bytes()) {
        Err(_) => true,
        Ok(m) => m.validate().is_err(),
    };
    assert!(refused);
}

#[test]
fn config_schemas_are_core_compatible_and_match_the_reader() {
    let m = parsed(WINDOWS);
    check_config_schema(&m["configSchema"]).unwrap();
    check_config_schema(&m["remote"]["instanceSchema"]).unwrap();
    let pipe = json!({"daemon": {"controlAddress": "\\\\.\\pipe\\lapis-p2p-1"}});
    assert!(validate_config(&m["configSchema"], &pipe).is_empty());
    assert!(address_from(&pipe.to_string(), true).is_ok());
    let empty = json!({"daemon": {"controlAddress": ""}});
    assert!(!validate_config(&m["configSchema"], &empty).is_empty());
    assert!(address_from(&empty.to_string(), true).is_err());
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
