//! The too-wide check held to lapis-core's published list: `fixtures/core/too-wide.json`, a
//! byte-for-byte copy of lapis-core v0.1.0-beta.11 `protocol/v1/fixtures/rules/too-wide.json`.
//! Every judged case, every folder and every anchor of it; offline, no core checkout.

use lapis_meta_steam::too_wide_for_tests;
use serde_json::{Map, Value};

const PUBLISHED: &str = include_str!("../../../fixtures/core/too-wide.json");

fn published() -> Value {
    serde_json::from_str(PUBLISHED).unwrap()
}

fn folders(fixture: &Value) -> Vec<String> {
    let folders = fixture["folders"].as_array().unwrap();
    assert!(!folders.is_empty());
    folders
        .iter()
        .map(|f| f.as_str().unwrap().to_owned())
        .collect()
}

fn anchors<'a>(fixture: &'a Value, key: &str) -> &'a Map<String, Value> {
    let anchors = fixture[key].as_object().unwrap();
    assert!(!anchors.is_empty(), "{key}");
    anchors
}

/// Too wide with no include patterns.
fn wide(path: &str) -> bool {
    too_wide_for_tests(path, None, &[])
}

/// `base/folder`, without the slash when the folder is the anchor itself.
fn join(base: &str, folder: &str) -> String {
    if folder.is_empty() {
        base.to_owned()
    } else {
        format!("{base}/{folder}")
    }
}

#[test]
fn every_published_case_is_judged_as_core_judges_it() {
    let fixture = published();
    let cases = fixture["cases"].as_array().unwrap();
    assert!(!cases.is_empty());
    let mut wrong = Vec::new();
    for case in cases {
        let path = case["path"].as_str().unwrap();
        let working_dir = case.get("workingDir").map(|d| d.as_str().unwrap());
        let include: Vec<String> = case
            .get("include")
            .map(|i| {
                let patterns = i.as_array().unwrap();
                patterns
                    .iter()
                    .map(|p| p.as_str().unwrap().to_owned())
                    .collect()
            })
            .unwrap_or_default();
        let expected = case["tooWide"].as_bool().unwrap();
        if too_wide_for_tests(path, working_dir, &include) != expected {
            wrong.push(case.to_string());
        }
    }
    assert!(
        wrong.is_empty(),
        "judged otherwise than core:\n{}",
        wrong.join("\n")
    );
}

#[test]
fn every_published_folder_is_too_wide_below_the_profile() {
    for folder in folders(&published()) {
        for base in ["%USERPROFILE%", "~"] {
            let path = join(base, &folder);
            assert!(wide(&path), "{path}");
            let game = join(&path, "lapis-fixture-game");
            assert!(!wide(&game), "{game}");
        }
        let upper = join("%USERPROFILE%", &folder.to_uppercase());
        assert!(wide(&upper), "{upper}");
    }
}

#[test]
fn every_published_anchor_stands_for_its_folder() {
    let fixture = published();
    let folders = folders(&fixture);
    let windows = anchors(&fixture, "windowsAnchors")
        .iter()
        .map(|(name, folder)| (format!("%{name}%"), folder));
    let unix = anchors(&fixture, "unixAnchors")
        .iter()
        .map(|(anchor, folder)| (anchor.clone(), folder));
    for (prefix, stands_for) in windows.chain(unix) {
        let stands_for = stands_for.as_str().unwrap();
        for folder in &folders {
            let path = join(&prefix, folder);
            let below = match (stands_for.is_empty(), folder.is_empty()) {
                (true, _) => folder.clone(),
                (false, true) => stands_for.to_owned(),
                (false, false) => format!("{stands_for}/{folder}"),
            };
            let expected = folders.contains(&below);
            assert_eq!(wide(&path), expected, "{path} stands for {below:?}");
        }
    }
}
