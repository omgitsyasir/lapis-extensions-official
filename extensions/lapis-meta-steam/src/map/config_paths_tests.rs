use serde_json::{json, Value};

use super::*;
use crate::steam::appinfo::parse;

fn hints(ufs: Value, os: Os) -> ConfigHints {
    build(&parse(&ufs), os)
}

fn paths(hints: &ConfigHints) -> Vec<&str> {
    hints.hints.iter().map(|h| h.rule.path.as_str()).collect()
}

/// One save file, without overrides.
fn one(file: Value, os: Os) -> ConfigHints {
    hints(json!({"savefiles": {"0": file}}), os)
}

#[test]
fn classification() {
    for config in [
        "settings.ini",
        "*.cfg",
        "Prefs.conf",
        "keybinds.json",
        "options.ini",
        "game.config",
        "USER.PREFS",
        "Settings",
        "*config*",
    ] {
        assert!(is_config_like(config), "{config}");
    }
    for other in [
        "*",
        "*.*",
        "*.sav",
        "save?.dat",
        "profile.json",
        "*.toml",
        "*.in?",
        "game.dat",
        "Synth.xml",
    ] {
        assert!(!is_config_like(other), "{other}");
    }
}

#[test]
fn only_this_os() {
    let ufs = json!({"savefiles": {
        "0": {"root": "WinAppDataLocal", "path": "Synth", "pattern": "*.cfg"},
        "1": {"root": "LinuxHome", "path": ".synth", "pattern": "Prefs.conf", "platforms": {"1": "Linux"}},
        "2": {"root": "gameinstall", "path": "", "pattern": "settings.ini"},
    }});
    let windows = hints(ufs.clone(), WINDOWS);
    assert_eq!(
        paths(&windows),
        ["%LOCALAPPDATA%/Synth/*.cfg", "{InstallDir}/settings.ini"]
    );
    assert_eq!(windows.left_out, 0);
    let linux = hints(ufs.clone(), LINUX);
    assert_eq!(
        paths(&linux),
        ["~/.synth/Prefs.conf", "{InstallDir}/settings.ini"]
    );
    assert_eq!(linux.left_out, 0);
    let mac = hints(ufs, MACOS);
    assert_eq!(paths(&mac), ["{InstallDir}/settings.ini"]);
    let nowhere = hints(
        json!({"savefiles": {"0": {"root": "gameinstall", "path": "", "pattern": "a.ini"}}}),
        0,
    );
    assert!(nowhere.hints.is_empty());
}

#[test]
fn root_overrides_give_the_other_os_its_path() {
    let ufs = json!({
        "savefiles": {"0": {"root": "gameinstall", "path": "Config", "pattern": "settings.ini"}},
        "rootoverrides": {"0": {"root": "gameinstall", "os": "Linux", "oscompare": "=",
            "useinstead": "LinuxXdgConfigHome", "addpath": "Synth"}},
    });
    let linux = hints(ufs.clone(), LINUX);
    assert_eq!(
        paths(&linux),
        ["$XDG_CONFIG_HOME/Synth/Config/settings.ini"]
    );
    let windows = hints(ufs, WINDOWS);
    assert_eq!(paths(&windows), ["{InstallDir}/Config/settings.ini"]);
}

#[test]
fn steam_id_tokens_are_left_out() {
    for path in ["Synth/{64BitSteamID}", "Synth/{Steam3AccountID}"] {
        let got = one(
            json!({"root": "WinAppDataRoaming", "path": path, "pattern": "options.ini"}),
            WINDOWS,
        );
        assert!(got.hints.is_empty(), "{path}");
        assert_eq!(got.left_out, 1, "{path}");
    }
}

#[test]
fn recursive_entries_are_left_out() {
    let got = one(
        json!({"root": "WinAppDataLocal", "path": "Synth", "pattern": "*.ini", "recursive": "1"}),
        WINDOWS,
    );
    assert!(got.hints.is_empty());
    assert_eq!(got.left_out, 1);
}

#[test]
fn too_wide_entries_are_left_out() {
    let cases = [
        ("WinAppDataRoaming", "", "game.ini"),
        ("WinMyDocuments", "My Games", "Synth.ini"),
        ("WinAppDataLocalLow", "", "settings.cfg"),
        ("WinSavedGames", "", "user.cfg"),
    ];
    for (root, path, pattern) in cases {
        let got = one(
            json!({"root": root, "path": path, "pattern": pattern}),
            WINDOWS,
        );
        let shown = paths(&got);
        assert!(got.hints.is_empty(), "{root}/{path}: {shown:?}");
        assert_eq!(got.left_out, 1, "{root}/{path}");
    }
}

#[test]
fn unmappable_roots_are_left_out() {
    let got = one(
        json!({"root": "MacHome", "path": "Library/Synth", "pattern": "settings.cfg"}),
        MACOS,
    );
    assert!(got.hints.is_empty());
    assert_eq!(got.left_out, 1);
}

#[test]
fn duplicates_are_dropped_silently() {
    let file = json!({"root": "WinAppDataLocal", "path": "Synth", "pattern": "*.cfg"});
    let twin = json!({"root": "WinAppDataLocal", "path": "Synth\\", "pattern": "*.cfg"});
    let got = hints(json!({"savefiles": {"0": file, "1": twin}}), WINDOWS);
    assert_eq!(paths(&got), ["%LOCALAPPDATA%/Synth/*.cfg"]);
    assert_eq!(got.left_out, 0);
}

#[test]
fn at_most_32_in_order() {
    let files: serde_json::Map<String, Value> = (0..40)
        .map(|n| {
            let file =
                json!({"root": "WinAppDataLocal", "path": "Synth", "pattern": format!("{n}.ini")});
            (n.to_string(), file)
        })
        .collect();
    let got = hints(json!({"savefiles": files}), WINDOWS);
    assert_eq!(got.hints.len(), 32);
    assert_eq!(got.left_out, 8);
    for (n, hint) in got.hints.iter().enumerate() {
        assert_eq!(hint.rule.path, format!("%LOCALAPPDATA%/Synth/{n}.ini"));
    }
}

#[test]
fn every_hint_is_a_plain_suggestion() {
    let ufs = json!({"savefiles": {
        "0": {"root": "WinAppDataLocal", "path": "Synth", "pattern": "*.cfg"},
        "1": {"root": "WinAppDataLocal", "path": "Synth", "pattern": "*.sav"},
        "2": {"root": "WinAppDataLocal", "path": "Synth", "pattern": "*"},
        "3": {"root": "WinAppDataRoaming", "path": "Synth", "pattern": "keybinds.json"},
    }});
    let got = hints(ufs, WINDOWS);
    assert_eq!(
        paths(&got),
        [
            "%LOCALAPPDATA%/Synth/*.cfg",
            "%APPDATA%/Synth/keybinds.json"
        ]
    );
    assert_eq!(got.left_out, 0);
    assert!(REASON.len() <= 256);
    for hint in &got.hints {
        assert!(!hint.rule.snapshot);
        assert_eq!(hint.reason, REASON);
    }
}
