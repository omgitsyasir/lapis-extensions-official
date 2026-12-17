//! P8: the per-platform manifest templates, provisional against lapis-core v0.1.0-beta.11.
//! Beta.11 does not know the permission `friends`; the release that adds `friends` flips the
//! gap test.

use lapis_domain::{
    check_config_schema, validate_config, ExtensionFile, ExtensionKind, ExtensionManifest,
    ServiceStart, SCHEMA_VERSION,
};
use lapis_p2p_friends::config::address_from;
use serde_json::{json, Value};

const WINDOWS: &str = include_str!("../lapis-extension.windows.json");
const LINUX: &str = include_str!("../lapis-extension.linux.json");

fn parsed(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

#[test]
fn templates_are_exact() {
    for (platform, entry, text) in [
        ("windows", "bin/lapis-p2p-friends.exe", WINDOWS),
        ("linux", "bin/lapis-p2p-friends", LINUX),
    ] {
        let m = parsed(text);
        let want = json!({
            "schemaVersion": 2,
            "id": "lapis-p2p-friends",
            "version": env!("CARGO_PKG_VERSION"),
            "kind": "Service",
            "displayName": "Friends transport (lapis-p2p)",
            "provides": ["service:friends"],
            "permissions": ["network", "friends"],
            "platforms": [platform],
            "entryPoints": [entry],
            "configSchema": m["configSchema"].clone(),
            "service": {"start": "open"},
        });
        assert_eq!(m, want, "{platform}");
    }
    let (w, l) = (parsed(WINDOWS), parsed(LINUX));
    assert_eq!(w["configSchema"], l["configSchema"]);
}

#[test]
fn the_version_equals_the_cargo_version() {
    for text in [WINDOWS, LINUX] {
        assert_eq!(parsed(text)["version"], env!("CARGO_PKG_VERSION"));
    }
}

/// The gap, pinned: a beta.11 host cannot read the permission `friends`. When the release that
/// adds `friends` is the pin, this test is replaced by the real read (see `replace_when_real` in
/// the plan).
#[test]
fn friends_permission_is_unknown_to_core_beta11() {
    for text in [WINDOWS, LINUX] {
        let refusal = match ExtensionManifest::from_json(text.as_bytes()) {
            Err(e) => e.to_string(),
            Ok(m) => m
                .validate()
                .expect_err("beta.11 must not accept `friends` (the pin moved: flip this test)")
                .to_string(),
        };
        // The refusal is about the permission, not some other defect of the template.
        assert!(
            refusal.contains("friends"),
            "the refusal must name `friends`, got: {refusal}"
        );
    }
}

/// Everything except the unknown permission is what a beta.11 host accepts: the same template
/// with `friends` swapped for `library` reads and validates.
#[test]
fn the_host_reads_the_templates_when_the_friends_permission_is_swapped_out() {
    for (platform, text) in [("windows", WINDOWS), ("linux", LINUX)] {
        let mut value = parsed(text);
        value["permissions"] = json!(["network", "library"]);
        let swapped = value.to_string();
        let mut m = ExtensionManifest::from_json(swapped.as_bytes()).unwrap();
        assert_eq!(m.schema_version, SCHEMA_VERSION);
        assert_eq!(m.kind, ExtensionKind::Service);
        assert_eq!(m.platforms, [platform]);
        let provides: Vec<String> = m.provides.iter().map(ToString::to_string).collect();
        assert_eq!(provides, ["service:friends"]);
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
        assert_eq!(m.service_start(), Some(ServiceStart::Open));
        assert!(m.service_events().is_empty());
        check_config_schema(m.config_schema.as_ref().unwrap()).unwrap();
    }
}

/// Core lists a Service only when it provides a `service:<key>` capability, so it never
/// starts one without it.
#[test]
fn friends_manifest_declares_a_service_capability() {
    for text in [WINDOWS, LINUX] {
        let m = parsed(text);
        let provides = m["provides"].as_array().unwrap();
        assert!(!provides.is_empty());
        for key in provides {
            assert!(key.as_str().unwrap().starts_with("service:"), "{key}");
        }
    }
}

#[test]
fn config_schema_is_core_compatible_and_matches_the_reader() {
    let m = parsed(WINDOWS);
    check_config_schema(&m["configSchema"]).unwrap();
    let pipe = json!({"daemon": {"controlAddress": "\\\\.\\pipe\\lapis-p2p-1"}});
    assert!(validate_config(&m["configSchema"], &pipe).is_empty());
    assert!(address_from(&pipe.to_string(), true).is_ok());
    let empty = json!({"daemon": {"controlAddress": ""}});
    assert!(!validate_config(&m["configSchema"], &empty).is_empty());
    assert!(address_from(&empty.to_string(), true).is_err());
}

#[test]
fn ids_and_entry_points_are_valid() {
    for text in [WINDOWS, LINUX] {
        let m = parsed(text);
        for member in ["id", "version"] {
            let name = m[member].as_str().unwrap();
            assert!(!name.is_empty() && name.len() <= 64);
            assert!(name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "._-+".contains(c)));
        }
        let entry = m["entryPoints"][0].as_str().unwrap();
        assert!(entry.starts_with("bin/lapis-p2p-friends"));
        assert!(!entry.contains(".."));
    }
}

#[test]
fn there_is_no_files_signature_remote_or_service_events() {
    for text in [WINDOWS, LINUX] {
        let m = parsed(text);
        for absent in ["files", "signature", "remote", "gameSettingsSchema"] {
            assert!(m.get(absent).is_none(), "{absent}");
        }
        assert!(m["service"].get("events").is_none());
    }
}
