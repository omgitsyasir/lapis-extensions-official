//! The per-platform manifest templates and the pinned daemon hashes.

use lapis_domain::{ExtensionFile, ExtensionKind, ExtensionManifest, SCHEMA_VERSION};
use regex::Regex;
use serde_json::{json, Value};

const WINDOWS: &str = include_str!("../lapis-extension.windows.json");
const LINUX: &str = include_str!("../lapis-extension.linux.json");
const SHA256: &str = include_str!("../../../packaging/lapis-p2p/daemon.sha256");
const MPL: &str = include_str!("../../../packaging/lapis-p2p/LICENSE-MPL-2.0.txt");
const NOTICE: &str = include_str!("../../../packaging/lapis-p2p/NOTICE");

fn expected(platform: &str, entry_points: [&str; 2]) -> Value {
    json!({
        "schemaVersion": 2,
        "id": "lapis-p2p",
        "version": env!("CARGO_PKG_VERSION"),
        "kind": "Acquisition",
        "displayName": "Peer-to-peer (lapis-p2p)",
        "provides": ["acquisition:p2p"],
        "permissions": ["network"],
        "platforms": [platform],
        "entryPoints": entry_points,
    })
}

#[test]
fn templates_are_exact() {
    let windows: Value = serde_json::from_str(WINDOWS).unwrap();
    let linux: Value = serde_json::from_str(LINUX).unwrap();
    assert_eq!(
        windows,
        expected(
            "windows",
            ["bin/lapis-p2p-acquire.exe", "bin/lapis-p2p.exe"]
        )
    );
    assert_eq!(
        linux,
        expected("linux", ["bin/lapis-p2p-acquire", "bin/lapis-p2p"])
    );
}

#[test]
fn sidecar_is_first_and_daemon_second() {
    for text in [WINDOWS, LINUX] {
        let manifest: Value = serde_json::from_str(text).unwrap();
        let entries = manifest["entryPoints"].as_array().unwrap();
        assert!(entries[0].as_str().unwrap().contains("lapis-p2p-acquire"));
        let daemon = entries[1].as_str().unwrap();
        assert!(daemon == "bin/lapis-p2p" || daemon == "bin/lapis-p2p.exe");
    }
}

#[test]
fn names_and_provides_are_valid() {
    let provides = Regex::new("^acquisition:[a-z0-9._-]{1,64}$").unwrap();
    for text in [WINDOWS, LINUX] {
        let manifest: Value = serde_json::from_str(text).unwrap();
        for member in ["id", "version"] {
            let name = manifest[member].as_str().unwrap();
            assert!(!name.is_empty() && name.len() <= 64);
            assert!(!name.starts_with('.') && !name.ends_with('.'));
            assert!(name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "._-+".contains(c)));
        }
        assert_eq!(manifest["version"], env!("CARGO_PKG_VERSION"));
        for entry in manifest["provides"].as_array().unwrap() {
            assert!(provides.is_match(entry.as_str().unwrap()));
        }
    }
}

#[test]
fn daemon_hashes_are_pinned() {
    assert!(SHA256.ends_with('\n') && !SHA256.contains('\r'));
    let line = Regex::new("^[0-9a-f]{64}  (lapis-p2p_v0.1.0_[a-z0-9_.]+)$").unwrap();
    let lines: Vec<&str> = SHA256.lines().collect();
    assert_eq!(lines.len(), 2);
    let names: Vec<&str> = lines
        .iter()
        .map(|l| line.captures(l).expect(l).get(1).unwrap().as_str())
        .collect();
    assert_eq!(
        names,
        [
            "lapis-p2p_v0.1.0_windows_amd64.exe",
            "lapis-p2p_v0.1.0_linux_amd64"
        ]
    );
    assert!(!SHA256.contains("-core") && !SHA256.contains("-full"));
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

/// Read the way a beta.6 host reads the packed manifest, with the `files` that
/// `lapis-extpack` adds stood in by one entry per entry point.
#[test]
fn the_host_reads_the_templates() {
    for (platform, text) in [("windows", WINDOWS), ("linux", LINUX)] {
        let mut m = ExtensionManifest::from_json(text.as_bytes()).unwrap();
        assert_eq!(m.schema_version, SCHEMA_VERSION);
        assert_eq!(m.kind, ExtensionKind::Acquisition);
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

#[test]
fn the_daemon_licence_is_vendored() {
    assert!(MPL.starts_with("Mozilla Public License Version 2.0"));
    assert!(NOTICE.contains("lapis-p2p") && NOTICE.contains("MPL-2.0"));
}
