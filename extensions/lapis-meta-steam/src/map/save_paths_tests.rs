use serde_json::{json, Value};

use super::*;
use crate::steam::appinfo::parse;

fn hints(ufs: Value) -> Hints {
    build(&parse(&ufs))
}

fn rule(path: &str, os: &[&'static str], include: &[&str]) -> SavePath {
    SavePath {
        path: path.to_owned(),
        os: os.to_vec(),
        include: include.iter().map(|p| (*p).to_owned()).collect(),
        recursive: false,
        store: None,
    }
}

fn recursive(mut rule: SavePath) -> SavePath {
    rule.recursive = true;
    rule
}

fn steam(mut rule: SavePath) -> SavePath {
    rule.store = Some("steam");
    rule
}

/// One save file, without overrides.
fn one(root: &str, path: &str, pattern: &str) -> Hints {
    hints(json!({"savefiles": {"0": {"root": root, "path": path, "pattern": pattern}}}))
}

#[test]
fn celeste() {
    let got = hints(json!({
        "savefiles": {"0": {"path": "Saves", "pattern": "*.celeste", "root": "gameinstall"}},
        "rootoverrides": {
            "1": {"addpath": "Celeste", "os": "Linux", "oscompare": "=", "root": "gameinstall", "useinstead": "LinuxXdgDataHome"},
            "2": {"addpath": "Celeste", "os": "MacOS", "oscompare": "=", "root": "gameinstall", "useinstead": "MacAppSupport"},
        },
    }));
    let expected = [
        rule("{InstallDir}/Saves", &["windows"], &["*.celeste"]),
        rule("$XDG_DATA_HOME/Celeste/Saves", &["linux"], &["*.celeste"]),
    ];
    assert_eq!(got.rules, expected);
    assert_eq!(got.left_out, 1);
}

#[test]
fn hollow_knight() {
    let got = hints(json!({
        "savefiles": {"0": {"root": "WinAppDataLocalLow", "path": "Team Cherry/Hollow Knight", "pattern": "*.dat"}},
        "rootoverrides": {
            "0": {"root": "WinAppDataLocalLow", "os": "MacOS", "oscompare": "=", "useinstead": "MacHome",
                  "pathtransforms": {"0": {"find": "Team Cherry/Hollow Knight", "replace": "/Library/Application Support/unity.Team Cherry.Hollow Knight"}}},
            "1": {"root": "WinAppDataLocalLow", "os": "Linux", "oscompare": "=", "useinstead": "LinuxHome",
                  "pathtransforms": {"0": {"find": "Team Cherry/Hollow Knight", "replace": ".config/unity3d/Team Cherry/Hollow Knight"}}},
        },
    }));
    let expected = [
        rule(
            "%LOCALLOW%/Team Cherry/Hollow Knight",
            &["windows"],
            &["*.dat"],
        ),
        rule(
            "~/.config/unity3d/Team Cherry/Hollow Knight",
            &["linux"],
            &["*.dat"],
        ),
    ];
    assert_eq!(got.rules, expected);
    assert_eq!(got.left_out, 1);
}

#[test]
fn stardew_valley() {
    let got = hints(json!({
        "savefiles": {"0": {"root": "WinAppDataRoaming", "path": "StardewValley/Saves", "pattern": "*", "recursive": "1"}},
        "rootoverrides": {"0": {"root": "WinAppDataRoaming", "os": "Linux", "oscompare": "=", "useinstead": "LinuxHome",
            "pathtransforms": {"0": {"find": "StardewValley/Saves", "replace": ".config/StardewValley/Saves"}}}},
    }));
    let expected = [
        recursive(rule("%APPDATA%/StardewValley/Saves", &["windows"], &["*"])),
        recursive(rule("~/.config/StardewValley/Saves", &["linux"], &["*"])),
    ];
    assert_eq!(got.rules, expected);
}

#[test]
fn steam_ids_become_store_tokens() {
    let got = hints(json!({"savefiles": {"0": {"root": "WinAppDataRoaming",
        "path": "EldenRing/{64BitSteamID}", "pattern": "ER0000.sl2", "platforms": {"1": "Windows"}}}}));
    let expected = steam(rule(
        "%APPDATA%/EldenRing/{StoreUserId}",
        &["windows"],
        &["ER0000.sl2"],
    ));
    assert_eq!(got.rules, [expected]);

    let got = one("gameinstall", "portal2/SAVE/{64BitSteamID}", "*.sav");
    let expected = steam(rule(
        "{InstallDir}/portal2/SAVE/{StoreUserId}",
        &[],
        &["*.sav"],
    ));
    assert_eq!(got.rules, [expected]);

    let got = one("WinAppDataLocal", "Game/{Steam3AccountID}", "*.sav");
    let expected = steam(rule(
        "%LOCALAPPDATA%/Game/{StoreAccountId}",
        &["windows"],
        &["*.sav"],
    ));
    assert_eq!(got.rules, [expected]);
}

#[test]
fn patterns_of_one_folder_are_merged() {
    let got = hints(json!({"savefiles": {
        "0": {"root": "WinAppDataRoaming", "path": "SEGA/Metaphor/Steam/{64BitSteamID}", "pattern": "save****.sav"},
        "1": {"root": "WinAppDataRoaming", "path": "SEGA/Metaphor/Steam/{64BitSteamID}", "pattern": "system.sav"},
        "2": {"root": "WinAppDataRoaming", "path": "SEGA/Metaphor/Steam/{64BitSteamID}", "pattern": "system_demo.sav"},
        "3": {"root": "WinAppDataRoaming", "path": "SEGA/Metaphor/Steam/{64BitSteamID}", "pattern": "system.sav"},
    }}));
    let include = ["save****.sav", "system.sav", "system_demo.sav"];
    let path = "%APPDATA%/SEGA/Metaphor/Steam/{StoreUserId}";
    assert_eq!(got.rules, [steam(rule(path, &["windows"], &include))]);
    assert_eq!(got.left_out, 0);
}

#[test]
fn every_windows_root_has_its_token() {
    let got = one("WinMyDocuments", "Saved Games/Hades", "Profile*.sav");
    let expected = rule(
        "%DOCUMENTS%/Saved Games/Hades",
        &["windows"],
        &["Profile*.sav"],
    );
    assert_eq!(got.rules, [expected]);

    let got = hints(json!({"savefiles": {"0": {"root": "winsavedgames",
        "path": "CD Projekt Red/Cyberpunk 2077", "pattern": "*", "recursive": "1"}}}));
    let expected = rule(
        "%SAVEDGAMES%/CD Projekt Red/Cyberpunk 2077",
        &["windows"],
        &["*"],
    );
    assert_eq!(got.rules, [recursive(expected)]);
}

#[test]
fn not_equal_overrides_take_the_other_oses() {
    let file = json!({"root": "gameinstall", "path": "Save", "pattern": "*.sav"});
    let got = hints(json!({
        "savefiles": {"0": file},
        "rootoverrides": {"0": {"root": "gameinstall", "os": "Windows", "oscompare": "!=", "addpath": "x"}},
    }));
    let expected = [
        rule("{InstallDir}/Save", &["windows"], &["*.sav"]),
        rule("{InstallDir}/x/Save", &["linux", "macos"], &["*.sav"]),
    ];
    assert_eq!(got.rules, expected);

    let got = hints(json!({
        "savefiles": {"0": file},
        "rootoverrides": {"0": {"root": "gameinstall", "os": "Windows", "oscompare": "<", "addpath": "x"}},
    }));
    assert!(got.rules.is_empty());
    assert_eq!(got.left_out, 1);
}

#[test]
fn what_cannot_be_said_is_left_out() {
    let cases = [
        ("AndroidExternalData", "Game", "*.sav"),
        ("WinAppDataRoaming", "Game", "sub/x"),
        ("WinAppDataRoaming", "Game", ""),
        ("WinAppDataRoaming", "Game", "{64BitSteamID}.sav"),
        ("WinAppDataRoaming", "Game/../Other", "*.sav"),
        ("WinAppDataRoaming", "C:/Game", "*.sav"),
        ("WinAppDataRoaming", "Game/{UnknownToken}", "*.sav"),
        ("WinAppDataRoaming", "", "*.sav"),
        ("WinMyDocuments", "/", "*.sav"),
        ("WinSavedGames", "", "*.sav"),
        ("MacHome", "Library/Game", "*.sav"),
    ];
    for (root, path, pattern) in cases {
        let got = one(root, path, pattern);
        assert!(got.rules.is_empty(), "{root} {path} {pattern}");
        assert_eq!(got.left_out, 1, "{root} {path} {pattern}");
    }
    let file = |platforms: Value| json!({"savefiles": [{"root": "WinAppDataRoaming", "path": "Game", "pattern": "*", "platforms": platforms}]});
    for platforms in [json!(["Android"]), json!({"1": "Linux"})] {
        let got = hints(file(platforms.clone()));
        assert!(got.rules.is_empty(), "{platforms}");
        assert_eq!(got.left_out, 1, "{platforms}");
    }
}

#[test]
fn at_most_256_rules_are_sent() {
    let files: Vec<Value> = (0..300)
        .map(|n| json!({"root": "WinAppDataRoaming", "path": format!("Game{n}"), "pattern": "*"}))
        .collect();
    let got = hints(json!({ "savefiles": files }));
    assert_eq!(got.rules.len(), 256);
    assert_eq!(got.left_out, 44);
    assert_eq!(got.rules[255].path, "%APPDATA%/Game255");
}

#[test]
fn more_than_64_patterns_make_another_rule() {
    let files: Vec<Value> = (0..70)
        .map(
            |n| json!({"root": "WinAppDataRoaming", "path": "Game", "pattern": format!("{n}.sav")}),
        )
        .collect();
    let got = hints(json!({ "savefiles": files }));
    let counts: Vec<usize> = got.rules.iter().map(|r| r.include.len()).collect();
    assert_eq!(counts, [64, 6]);
    assert_eq!(got.rules[1].include[0], "64.sav");
    assert_eq!(got.left_out, 0);
}

#[test]
fn the_first_override_of_an_os_wins() {
    let got = hints(json!({
        "savefiles": [{"root": "gameinstall", "path": "Save", "pattern": "*"}],
        "rootoverrides": [
            {"root": "GameInstall", "os": "linux", "useinstead": "LinuxHome", "addpath": ".a"},
            {"root": "gameinstall", "os": "Linux", "useinstead": "LinuxHome", "addpath": ".b"},
            {"root": "gameinstall", "os": "Android", "useinstead": "LinuxHome", "addpath": ".c"},
        ],
    }));
    let expected = [
        rule("{InstallDir}/Save", &["windows", "macos"], &["*"]),
        rule("~/.a/Save", &["linux"], &["*"]),
    ];
    assert_eq!(got.rules, expected);
}

#[test]
fn complex_overrides_are_left_out() {
    let got = hints(json!({
        "savefiles": [{"root": "WinSavedGames", "path": "Synth", "pattern": "*"}],
        "rootoverrides": [{"root": "WinSavedGames", "os": "Linux", "useinstead": "LinuxHome",
            "addpath": "x", "pathtransforms": [{"find": "Synth", "replace": ".synth"}]}],
    }));
    assert_eq!(
        got.rules,
        [rule("%SAVEDGAMES%/Synth", &["windows"], &["*"])]
    );
    assert_eq!(got.left_out, 1);

    let got = hints(json!({
        "savefiles": [{"root": "WinSavedGames", "path": "Synth/Sub", "pattern": "*"}],
        "rootoverrides": [{"root": "WinSavedGames", "os": "Linux", "useinstead": "LinuxHome",
            "pathtransforms": [{"find": "Syn", "replace": "no"}, {"find": "\\Synth\\", "replace": "/.synth/"}]}],
    }));
    assert_eq!(got.rules[1], rule("~/.synth/Sub", &["linux"], &["*"]));
}

#[test]
fn array_lists_give_the_same_rules() {
    let keyed = json!({
        "savefiles": {"0": {"root": "gameinstall", "path": "Saves", "pattern": "*.sav"}, "1": {"root": "WinAppDataRoaming", "path": "G", "pattern": "*", "platforms": {"0": "Windows"}}},
        "rootoverrides": {"1": {"root": "gameinstall", "os": "Linux", "oscompare": "=", "useinstead": "LinuxXdgDataHome", "addpath": "G"}},
    });
    let listed = json!({
        "savefiles": [{"root": "gameinstall", "path": "Saves", "pattern": "*.sav"}, {"root": "WinAppDataRoaming", "path": "G", "pattern": "*", "platforms": ["Windows"]}],
        "rootoverrides": [{"root": "gameinstall", "os": "Linux", "oscompare": "=", "useinstead": "LinuxXdgDataHome", "addpath": "G"}],
    });
    let (keyed, listed) = (hints(keyed), hints(listed));
    assert_eq!(keyed.rules, listed.rules);
    assert_eq!(keyed.rules.len(), 3);
}
