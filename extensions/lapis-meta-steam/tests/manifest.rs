//! The manifest template, against what the schema asks of its members. The files, entry
//! point and signature are added when a package is made.

use serde_json::{json, Value};

const TEMPLATE: &str = include_str!("../lapis-extension.json");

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
