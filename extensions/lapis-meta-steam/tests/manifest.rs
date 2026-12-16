//! The JSON files shipped beside the program: the per-platform manifest templates, against
//! what schema v2 asks of their members (`files` is added by `lapis-extpack` when a package
//! is made), and their `configSchema`.

use lapis_domain::{
    check_config_schema, ExtensionFile, ExtensionKind, ExtensionManifest, SCHEMA_VERSION,
};
use lapis_meta_steam::config::{ApiKey, Settings};
use regex::Regex;
use serde_json::{json, Value};

const WINDOWS: &str = include_str!("../lapis-extension.windows.json");
const LINUX: &str = include_str!("../lapis-extension.linux.json");

fn config_schema() -> Value {
    let windows: Value = serde_json::from_str(WINDOWS).unwrap();
    let linux: Value = serde_json::from_str(LINUX).unwrap();
    assert_eq!(windows["configSchema"], linux["configSchema"]);
    windows["configSchema"].clone()
}

#[test]
fn the_host_takes_the_config_schema() {
    check_config_schema(&config_schema()).unwrap();
}

/// Whether `default` is a member anywhere in `value`.
fn has_default(value: &Value) -> bool {
    match value {
        Value::Object(members) => {
            members.contains_key("default") || members.values().any(has_default)
        }
        Value::Array(items) => items.iter().any(has_default),
        _ => false,
    }
}

#[test]
fn the_config_schema_agrees_with_the_program() {
    let schema = config_schema();
    assert_eq!(schema["type"], "object");
    assert!(schema.get("required").is_none());
    // The program applies its defaults itself, so an unset saveHints stays unset.
    assert!(!has_default(&schema));
    let key = &schema["properties"]["webApiKey"];
    assert_eq!(key["type"], "string");
    assert_eq!(key["format"], "secret");
    let pattern = Regex::new(key["pattern"].as_str().unwrap()).unwrap();

    let lower = "0123456789abcdef".repeat(2);
    let cases = [
        lower.clone(),
        lower.to_uppercase(),
        lower[1..].to_owned(),
        format!("{lower}0"),
        "g".repeat(32),
        "not a key".to_owned(),
    ];
    for text in cases {
        let taken = ApiKey::parse(&text).is_some();
        assert_eq!(pattern.is_match(&text), taken, "{text}");
    }
    // No key at all is fine for both.
    assert!(pattern.is_match(""));

    let hints = &schema["properties"]["saveHints"];
    assert_eq!(hints["type"], "boolean");
    assert!(hints["description"]
        .as_str()
        .unwrap()
        .contains("On by default."));
    assert!(Settings::default().save_hints);
}

fn expected(platform: &str, entry_point: &str) -> Value {
    json!({
        "schemaVersion": 2,
        "id": "lapis-meta-steam",
        "version": env!("CARGO_PKG_VERSION"),
        "kind": "MetadataProvider",
        "displayName": "Steam metadata",
        "provides": ["metadata:steam"],
        "permissions": ["network"],
        "platforms": [platform],
        "entryPoints": [entry_point],
        "configSchema": config_schema(),
    })
}

#[test]
fn templates_are_exact() {
    let windows: Value = serde_json::from_str(WINDOWS).unwrap();
    let linux: Value = serde_json::from_str(LINUX).unwrap();
    assert_eq!(windows, expected("windows", "bin/lapis-meta-steam.exe"));
    assert_eq!(linux, expected("linux", "bin/lapis-meta-steam"));
}

/// Schema v2 has no `publisherKey` or `signature`; `files` is added at pack time.
#[test]
fn the_templates_hold_only_template_members() {
    for text in [WINDOWS, LINUX] {
        let manifest: Value = serde_json::from_str(text).unwrap();
        for member in ["files", "publisherKey", "signature"] {
            assert!(manifest.get(member).is_none(), "{member}");
        }
    }
}

/// Read the way a beta.8 host reads the packed manifest, with the `files` that
/// `lapis-extpack` adds stood in by one entry per entry point. `validate` checks the
/// `configSchema` too.
#[test]
fn the_host_reads_the_templates() {
    for (platform, text) in [("windows", WINDOWS), ("linux", LINUX)] {
        let mut m = ExtensionManifest::from_json(text.as_bytes()).unwrap();
        assert_eq!(m.schema_version, SCHEMA_VERSION);
        assert_eq!(m.kind, ExtensionKind::MetadataProvider);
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
    }
}

/// The release workflow substitutes `{platform}` into `lapis-extension.{platform}.json`.
#[test]
fn the_templates_follow_the_release_naming() {
    for (platform, text) in [("windows", WINDOWS), ("linux", LINUX)] {
        let manifest: Value = serde_json::from_str(text).unwrap();
        assert_eq!(manifest["platforms"], json!([platform]));
    }
}

/// `id` is the package's folder name and `version` the version folder's.
#[test]
fn names_are_safe_as_folders() {
    for text in [WINDOWS, LINUX] {
        let manifest: Value = serde_json::from_str(text).unwrap();
        for member in ["id", "version"] {
            let name = manifest[member].as_str().unwrap();
            assert!(!name.is_empty() && name.len() <= 64);
            assert!(!name.starts_with('.') && !name.ends_with('.'));
            let allowed = |c: char| c.is_ascii_alphanumeric() || "._-+".contains(c);
            assert!(name.chars().all(allowed), "{name}");
        }
    }
}
