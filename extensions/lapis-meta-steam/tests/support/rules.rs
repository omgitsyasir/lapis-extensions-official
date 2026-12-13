//! A description read back: its lists, its images and the engine's rules for them.

use std::collections::HashSet;
use std::path::{Component, Path};

use serde_json::Value;

pub fn list<'a>(value: &'a Value, member: &str) -> &'a [Value] {
    value[member].as_array().map(Vec::as_slice).unwrap_or(&[])
}

/// Every image of a description that is not a screenshot.
pub fn copyable(description: &Value) -> Vec<&Value> {
    let artwork = list(description, "artwork").iter();
    let artwork = artwork.filter(|i| i["kind"] != "Screenshot");
    let headers = list(description, "dlc")
        .iter()
        .filter_map(|d| d.get("header"));
    let icons = list(description, "achievements")
        .iter()
        .flat_map(|a| [a.get("icon"), a.get("iconLocked")]);
    artwork.chain(headers).chain(icons.flatten()).collect()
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
