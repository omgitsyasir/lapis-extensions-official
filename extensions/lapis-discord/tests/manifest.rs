//! The per-platform manifest templates (kind `Service`), checked with lapis-core's own types
//! (lapis-domain at the pinned tag v0.1.0-beta.11), against the two schema files they copy and
//! against the events the service handles.

use lapis_discord::contract::events::KNOWN_TYPES;
use lapis_domain::{
    check_config_schema, check_game_settings_schema, ExtensionFile, ExtensionKind,
    ExtensionManifest, Permission, ServiceStart, SCHEMA_VERSION, SERVICE_EVENTS,
};
use serde_json::{json, Value};

const WINDOWS: &str = include_str!("../lapis-extension.windows.json");
const LINUX: &str = include_str!("../lapis-extension.linux.json");
const CONFIG: &str = include_str!("../config.schema.json");
const GAME: &str = include_str!("../game-settings.schema.json");

/// The events the manifest asks for, in core's contract order.
const EVENTS: [&str; 8] = [
    "runStarted",
    "runEnded",
    "runPidsChanged",
    "runAttributesChanged",
    "richPresence",
    "achievementUnlocked",
    "gameChanged",
    "gameExtensionSettingsChanged",
];

fn parsed(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

#[test]
fn templates_are_exact() {
    for (platform, entry, text) in [
        ("windows", "bin/lapis-discord.exe", WINDOWS),
        ("linux", "bin/lapis-discord", LINUX),
    ] {
        let m = parsed(text);
        let want = json!({
            "schemaVersion": 2,
            "id": "lapis-discord",
            "version": env!("CARGO_PKG_VERSION"),
            "kind": "Service",
            "displayName": "Discord Rich Presence",
            "provides": ["service:discord"],
            "permissions": ["library"],
            "platforms": [platform],
            "entryPoints": [entry],
            "configSchema": m["configSchema"].clone(),
            "gameSettingsSchema": m["gameSettingsSchema"].clone(),
            "service": {"start": "open", "events": EVENTS},
        });
        assert_eq!(m, want, "{platform}");
        for absent in ["files", "signature", "remote"] {
            assert!(m.get(absent).is_none(), "{platform}: {absent}");
        }
    }
}

/// Core lists a Service only when it provides a `service:<key>` capability, so it never
/// starts one without it.
#[test]
fn manifest_declares_a_service_capability() {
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
fn manifest_schemas_equal_the_schema_files() {
    for text in [WINDOWS, LINUX] {
        let m = parsed(text);
        assert_eq!(m["configSchema"], parsed(CONFIG));
        assert_eq!(m["gameSettingsSchema"], parsed(GAME));
    }
}

/// Read the way a beta.11 host reads the packed manifest, with the `files` that
/// `lapis-extpack` adds stood in by one entry per entry point.
#[test]
fn the_host_reads_the_templates() {
    for (platform, text) in [("windows", WINDOWS), ("linux", LINUX)] {
        let mut m = ExtensionManifest::from_json(text.as_bytes()).unwrap();
        assert_eq!(m.schema_version, SCHEMA_VERSION);
        assert_eq!(m.kind, ExtensionKind::Service);
        assert_eq!(m.platforms, [platform]);
        assert_eq!(m.permissions, [Permission::Library]);
        let provides: Vec<String> = m.provides.iter().map(ToString::to_string).collect();
        assert_eq!(provides, ["service:discord"]);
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
        assert_eq!(m.service_events(), EVENTS);
        check_config_schema(m.config_schema.as_ref().unwrap()).unwrap();
        check_game_settings_schema(m.game_settings_schema.as_ref().unwrap()).unwrap();
    }
}

#[test]
fn service_events_are_names_core_delivers() {
    for name in EVENTS {
        assert!(SERVICE_EVENTS.contains(&name), "{name}");
    }
    // statsUpdated is the only event core delivers that this service does not use.
    let unused: Vec<&str> = SERVICE_EVENTS
        .iter()
        .copied()
        .filter(|e| !EVENTS.contains(e))
        .collect();
    assert_eq!(unused, ["statsUpdated"]);
    // The parser handles exactly the listed events plus eventsDropped, which core sends to
    // every service unasked.
    let mut handled: Vec<&str> = KNOWN_TYPES
        .iter()
        .copied()
        .filter(|t| *t != "eventsDropped")
        .collect();
    handled.sort_unstable();
    let mut listed = EVENTS.to_vec();
    listed.sort_unstable();
    assert_eq!(handled, listed);
    assert!(KNOWN_TYPES.contains(&"eventsDropped"));
}
