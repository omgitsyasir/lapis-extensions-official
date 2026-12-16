//! A description read back: its lists, its images and the engine's rules for them.

use std::collections::HashSet;
use std::path::{Component, Path};

use lapis_domain::SavePathRule;
use serde_json::Value;

pub fn list<'a>(value: &'a Value, member: &str) -> &'a [Value] {
    value[member].as_array().map(Vec::as_slice).unwrap_or(&[])
}

/// Every image of a description that may have a file: not the screenshots, but the logo
/// and the trailer posters.
pub fn copyable(description: &Value) -> Vec<&Value> {
    let artwork = list(description, "artwork").iter();
    let artwork = artwork.filter(|i| i["kind"] != "Screenshot");
    let headers = list(description, "dlc")
        .iter()
        .filter_map(|d| d.get("header"));
    let icons = list(description, "achievements")
        .iter()
        .flat_map(|a| [a.get("icon"), a.get("iconLocked")]);
    let logo = description.get("logo");
    let posters = list(description, "trailers")
        .iter()
        .filter_map(|t| t.get("poster"));
    let more = artwork.chain(headers).chain(icons.flatten());
    more.chain(logo).chain(posters).collect()
}

/// What the engine checks before it takes any of a description, achievements and files.
pub fn assert_engine_rules(description: &Value, staging: &Path) {
    let mut names = HashSet::new();
    for achievement in list(description, "achievements") {
        let api_name = achievement["apiName"].as_str().unwrap();
        assert!(!api_name.trim().is_empty() && api_name.len() <= 256);
        assert!(names.insert(api_name.to_owned()));
        assert!(!achievement["name"].as_str().unwrap().trim().is_empty());
        if let Some(percent) = achievement.get("globalPercent") {
            assert!((0.0..=100.0).contains(&percent.as_f64().unwrap()));
        }
    }
    let web = |url: &Value| {
        let url = url.as_str().unwrap();
        (url.starts_with("https://") || url.starts_with("http://"))
            && !url.chars().any(char::is_control)
    };
    let shots = list(description, "screenshots");
    assert!(shots.len() <= 64);
    for shot in shots {
        assert!(web(&shot["full"]["remoteUrl"]) || shot["full"].get("file").is_some());
    }
    let trailers = list(description, "trailers");
    assert!(trailers.len() <= 16);
    for trailer in trailers {
        let streams: Vec<&Value> = ["webm", "mp4", "hls"]
            .iter()
            .filter_map(|m| trailer.get(m))
            .collect();
        assert!(!streams.is_empty());
        assert!(streams.into_iter().all(web));
    }
    let save_paths = list(description, "savePaths");
    assert!(save_paths.len() <= 256);
    for entry in save_paths {
        let path = entry["path"].as_str().unwrap();
        assert!(!path.trim().is_empty(), "{entry}");
        assert!(
            !path.starts_with(['/', '\\']) && !path.contains(':'),
            "{path}"
        );
        assert!(!path.split(['/', '\\']).any(|s| s == ".."), "{path}");
        let rule: SavePathRule = serde_json::from_value(entry.clone()).unwrap();
        assert!(rule.include_is_valid(), "{entry}");
        if let Some(store) = &rule.store {
            let plain = |b: u8| b.is_ascii_alphanumeric() || b == b'-';
            assert!(!store.is_empty() && store.bytes().all(plain), "{store}");
        }
    }
    assert_config_hints(description);
    for image in copyable(description) {
        for member in ["file", "thumbFile"] {
            let Some(file) = image.get(member) else {
                continue;
            };
            let file = file.as_str().unwrap();
            assert!(!file.contains('\\'), "{file}");
            let path = Path::new(file);
            let plain = |c| matches!(c, Component::Normal(_));
            assert!(path.components().all(plain), "{file}");
            assert!(staging.join(path).is_file(), "{file}");
            let extension = path.extension().and_then(|e| e.to_str()).unwrap();
            let allowed = ["png", "jpg", "jpeg", "webp", "gif", "ico"];
            assert!(allowed.contains(&extension), "{file}");
        }
    }
}

/// `configPathHints` as the sidecar protocol has them: `{rule: {path, snapshot}, reason}`.
fn assert_config_hints(description: &Value) {
    let hints = list(description, "configPathHints");
    assert!(hints.len() <= 32);
    let mut paths = HashSet::new();
    for hint in hints {
        let members: HashSet<&str> = hint
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(members, HashSet::from(["rule", "reason"]), "{hint}");
        let reason = hint["reason"].as_str().unwrap();
        assert!(!reason.trim().is_empty() && reason.len() <= 256, "{hint}");
        let path = hint["rule"]["path"].as_str().unwrap();
        assert!(!path.trim().is_empty(), "{hint}");
        assert!(
            !path.starts_with(['/', '\\']) && !path.contains(':'),
            "{path}"
        );
        assert!(!path.split(['/', '\\']).any(|s| s == ".."), "{path}");
        assert!(!path.contains("{Store"), "{path}");
        assert!(hint["rule"]["snapshot"].is_boolean(), "{hint}");
        assert!(paths.insert(path.to_owned()), "{path}");
    }
}
