//! The JSON files shipped beside the program: the manifest template, against what the schema
//! asks of its members (the files, entry point and signature are added when a package is
//! made), and the schema of `config.json`.

use lapis_meta_steam::config::ApiKey;
use regex::Regex;
use serde_json::{json, Value};

const TEMPLATE: &str = include_str!("../lapis-extension.json");
const CONFIG_SCHEMA: &str = include_str!("../config.schema.json");

#[test]
fn the_config_schema_agrees_with_the_program() {
    let schema: Value = serde_json::from_str(CONFIG_SCHEMA).unwrap();
    assert_eq!(schema["type"], "object");
    assert!(schema.get("required").is_none());
    let key = &schema["properties"]["webApiKey"];
    assert_eq!(key["type"], "string");
    assert_eq!(key["writeOnly"], true);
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
}

#[test]
fn the_template_describes_this_extension() {
    let manifest: Value = serde_json::from_str(TEMPLATE).unwrap();
    let expected = json!({
        "schemaVersion": 1,
        "id": "lapis-meta-steam",
        "version": env!("CARGO_PKG_VERSION"),
        "kind": "MetadataProvider",
        "displayName": "Steam metadata",
        "provides": ["metadata:steam"],
        "permissions": ["network"],
        "platforms": ["windows", "linux"],
    });
    assert_eq!(manifest, expected);
}

/// `id` is the package's folder name and `version` the version folder's.
#[test]
fn names_are_safe_as_folders() {
    let manifest: Value = serde_json::from_str(TEMPLATE).unwrap();
    for member in ["id", "version"] {
        let name = manifest[member].as_str().unwrap();
        assert!(!name.is_empty() && name.len() <= 64);
        assert!(!name.starts_with('.') && !name.ends_with('.'));
        let allowed = |c: char| c.is_ascii_alphanumeric() || "._-+".contains(c);
        assert!(name.chars().all(allowed), "{name}");
    }
}
