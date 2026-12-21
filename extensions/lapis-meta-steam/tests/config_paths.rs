//! Config path hints from the steamcmd app info mirror, served from the fixtures.

mod support;

use serde_json::{json, Value};
use support::{
    answer, assert_engine_rules, celeste, describe_in, fixture, fixture_json, list, ok, terraria,
    DataDir, FixtureTransport, STEAMCMD,
};

/// How many requests went to the mirror.
fn asked(transport: &FixtureTransport) -> usize {
    let urls = transport.urls();
    urls.iter().filter(|url| url.starts_with(STEAMCMD)).count()
}

fn paths(description: &Value) -> Vec<&str> {
    let hints = list(description, "configPathHints").iter();
    hints.map(|h| h["rule"]["path"].as_str().unwrap()).collect()
}

/// The description of the made-up app 105600 whose Steam Cloud rules are `ufs`.
fn synthetic(ufs: &str, name: &str) -> (Value, DataDir) {
    let transport = terraria();
    transport.appinfo(105600, vec![ok(fixture(ufs))]);
    let dir = DataDir::new(name).staged();
    let description = describe_in(&transport, 105600, "en", &dir);
    assert_engine_rules(&description, &dir.staging());
    (description, dir)
}

#[test]
fn synthetic_config_ufs_becomes_the_expected_hints() {
    let (description, _dir) = synthetic("steamcmd/synthetic_config_ufs.json", "config-synthetic");
    let expected = if cfg!(windows) {
        Some(fixture_json("steamcmd/expected_config_hints_windows.json"))
    } else if cfg!(target_os = "linux") {
        Some(fixture_json("steamcmd/expected_config_hints_linux.json"))
    } else {
        None
    };
    let got = description.get("configPathHints").cloned();
    let shown = serde_json::to_string_pretty(&got).unwrap();
    if let Some(expected) = expected {
        assert_eq!(got, Some(expected), "differs from:\n{shown}");
    }
    let read: lapis_extensions::Description = serde_json::from_value(description).unwrap();
    assert!(!read.save_paths.is_empty());
}

#[test]
fn config_files_stay_in_save_paths() {
    let (description, _dir) = synthetic("steamcmd/synthetic_config_ufs.json", "config-kept");
    let saves = list(&description, "savePaths");
    let names = |pattern: &str| {
        saves.iter().any(|rule| {
            let include = rule["include"].as_array().unwrap();
            include.iter().any(|p| p == pattern)
        })
    };
    assert!(names("settings.ini"), "{saves:?}");
    assert!(names("*.cfg"), "{saves:?}");
}

#[test]
fn the_save_path_fixture_gives_its_config_file() {
    let (description, _dir) = synthetic("steamcmd/synthetic_ufs.json", "config-save-fixture");
    let expected: &[&str] = if cfg!(windows) {
        &["%LOCALAPPDATA%/Synth/settings.ini"]
    } else if cfg!(target_os = "linux") {
        &["~/.synth/*.cfg"]
    } else {
        &[]
    };
    assert_eq!(paths(&description), expected);
}

#[test]
fn save_hints_false_sends_no_config_hints() {
    let transport = terraria();
    transport.appinfo(
        105600,
        vec![ok(fixture("steamcmd/synthetic_config_ufs.json"))],
    );
    let dir = DataDir::with_config("config-off", json!({"saveHints": false}));
    let description = describe_in(&transport, 105600, "en", &dir);
    assert!(description.get("configPathHints").is_none());
    assert!(description.get("savePaths").is_none());
    // The app info is still read once for the library logo path; no save or config hints
    // are built from its rules.
    assert_eq!(asked(&transport), 1);
}

#[test]
fn a_failing_source_leaves_the_config_hints_out() {
    for (n, failure) in [answer(500, ""), ok("not json")].into_iter().enumerate() {
        let transport = terraria();
        let good = ok(fixture("steamcmd/synthetic_config_ufs.json"));
        transport.appinfo(105600, vec![failure, good]);
        let dir = DataDir::new(&format!("config-failing-{n}"));
        let description = describe_in(&transport, 105600, "en", &dir);
        assert!(description.get("configPathHints").is_none(), "case {n}");
        assert!(description.get("metadata").is_some(), "case {n}");
        assert_eq!(asked(&transport), 1, "case {n}");
    }
}

#[test]
fn celeste_has_no_config_hints() {
    let transport = celeste();
    let dir = DataDir::new("config-celeste");
    let description = describe_in(&transport, 504230, "en", &dir);
    assert!(!list(&description, "savePaths").is_empty());
    assert!(description.get("configPathHints").is_none());
}
