//! The game's Steam PICS app info, read straight from Steam's Connection Manager by an
//! anonymous logon (`steam::pics`). Only `ufs` (the Steam Cloud rules) and the library logo's
//! file name under `common.library_assets_full` are kept.
//!
//! The app info is a tree of strings and lists keyed `"0"`, `"1"`, ... (numbers may be
//! skipped); both are read leniently.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::cache::{Cache, APP_INFO};

/// Where one app's PICS app info comes from. The real source (`steam::pics`) logs on to
/// Steam's Connection Manager anonymously; tests answer from fixtures.
pub trait AppInfoSource: Sync {
    /// The app's PICS app info as a JSON object (`ufs`, `common`, ...), or `None` when Steam
    /// gives none for the app.
    fn app_info(&self, app_id: u32) -> Result<Option<Value>, AppInfoError>;
}

/// A PICS lookup that gave no answer or no readable one. It never fails a `describe`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppInfoError;

impl std::fmt::Display for AppInfoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Steam's app info could not be read")
    }
}

/// What one app info answer gives: the Steam Cloud rules and the library logo's file name.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct AppInfo {
    pub ufs: Option<Ufs>,
    /// A file name under `store_item_assets/steam/apps/<appid>/` (`<hash>/logo_2x.png`, or
    /// `logo_2x.png` for older apps); `None` when the app info has no library logo.
    pub library_logo: Option<String>,
}

/// What is kept of one app info: only the parts that are read, in the cache or in one run.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Kept {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ufs: Option<Value>,
    /// Only the `library_logo` member of `common.library_assets_full`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    library_logo: Option<Value>,
}

/// The Steam Cloud rules of one app.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Ufs {
    pub savefiles: Vec<SaveFile>,
    pub overrides: Vec<RootOverride>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct SaveFile {
    pub root: String,
    pub path: String,
    pub pattern: Option<String>,
    pub platforms: Vec<String>,
    pub recursive: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct RootOverride {
    pub root: String,
    pub os: String,
    pub oscompare: Option<String>,
    pub useinstead: Option<String>,
    pub addpath: Option<String>,
    /// `(find, replace)`.
    pub transforms: Vec<(String, String)>,
}

/// The game's app info; `None` when Steam knows no such app or gives neither rules nor a
/// logo. The cache, when given, keeps the trimmed answer for [`APP_INFO`].
pub(crate) fn fetch(
    cache: Option<&Cache<'_>>,
    app_id: u32,
    source: &dyn AppInfoSource,
) -> Result<Option<AppInfo>, AppInfoError> {
    let key = cache_key(app_id);
    let load = || match source.app_info(app_id)? {
        Some(raw) => Ok(kept(&raw)),
        None => Ok(Kept::default()),
    };
    let kept = match cache {
        Some(cache) => cache.get_or_load(&key, APP_INFO, load)?,
        None => load()?,
    };
    Ok(app_info(&kept))
}

/// The cache key of one app's trimmed PICS app info.
fn cache_key(app_id: u32) -> String {
    format!("pics://appinfo/{app_id}")
}

/// Only `ufs` and the `library_logo` member of `common.library_assets_full` are kept.
fn kept(raw: &Value) -> Kept {
    let ufs = raw.get("ufs").filter(|u| u.is_object()).cloned();
    let library_logo = raw
        .get("common")
        .and_then(|common| common.get("library_assets_full"))
        .and_then(|assets| assets.get("library_logo"))
        .filter(|logo| logo.is_object())
        .cloned();
    Kept { ufs, library_logo }
}

fn app_info(kept: &Kept) -> Option<AppInfo> {
    let ufs = kept.ufs.as_ref().map(parse);
    let library_logo = logo_file(kept.library_logo.as_ref());
    if ufs.is_none() && library_logo.is_none() {
        return None;
    }
    Some(AppInfo { ufs, library_logo })
}

/// The library logo named in PICS `library_assets_full`: the English 2x image when present,
/// else the 2x image in another language, else the English 1x image, else any 1x image.
/// Only a relative path on the CDN is accepted.
fn logo_file(logo: Option<&Value>) -> Option<String> {
    let logo = logo?;
    let in_group = |group: &str, language: Option<&str>| {
        let langs = logo.get(group)?;
        let picked = match language {
            Some(lang) => langs.get(lang),
            None => langs.as_object().and_then(|map| map.values().next()),
        };
        picked.and_then(Value::as_str).map(str::to_owned)
    };
    let file = in_group("image2x", Some("english"))
        .or_else(|| in_group("image2x", None))
        .or_else(|| in_group("image", Some("english")))
        .or_else(|| in_group("image", None))?;
    crate::map::artwork::safe(&file).then_some(file)
}

/// Reads `ufs.savefiles` and `ufs.rootoverrides`; entries without a `root` are skipped.
pub(crate) fn parse(ufs: &Value) -> Ufs {
    let savefiles = items(ufs.get("savefiles"))
        .into_iter()
        .filter_map(|entry| {
            Some(SaveFile {
                root: text(entry.get("root"))?,
                path: text(entry.get("path")).unwrap_or_default(),
                pattern: text(entry.get("pattern")),
                platforms: items(entry.get("platforms"))
                    .into_iter()
                    .filter_map(|p| text(Some(p)))
                    .collect(),
                recursive: flag(entry.get("recursive")),
            })
        })
        .collect();
    let overrides = items(ufs.get("rootoverrides"))
        .into_iter()
        .filter_map(|entry| {
            let transforms = items(entry.get("pathtransforms"))
                .into_iter()
                .filter(|t| t.is_object())
                .map(|t| {
                    let find = text(t.get("find")).unwrap_or_default();
                    (find, text(t.get("replace")).unwrap_or_default())
                })
                .collect();
            Some(RootOverride {
                root: text(entry.get("root"))?,
                os: text(entry.get("os")).unwrap_or_default(),
                oscompare: text(entry.get("oscompare")),
                useinstead: text(entry.get("useinstead")),
                addpath: text(entry.get("addpath")),
                transforms,
            })
        })
        .collect();
    Ufs {
        savefiles,
        overrides,
    }
}

/// The entries of a list: an array, or an object keyed by indexes, in numeric order (keys
/// that are not numbers come after, by name). Entries that are not objects are dropped by
/// the callers that need objects.
fn items(list: Option<&Value>) -> Vec<&Value> {
    match list {
        Some(Value::Array(entries)) => entries.iter().collect(),
        Some(Value::Object(entries)) => {
            let mut keyed: Vec<(&String, &Value)> = entries.iter().collect();
            keyed.sort_by(
                |(a, _), (b, _)| match (a.parse::<u64>(), b.parse::<u64>()) {
                    (Ok(a), Ok(b)) => a.cmp(&b),
                    (Ok(_), Err(_)) => std::cmp::Ordering::Less,
                    (Err(_), Ok(_)) => std::cmp::Ordering::Greater,
                    (Err(_), Err(_)) => a.cmp(b),
                },
            );
            keyed.into_iter().map(|(_, value)| value).collect()
        }
        _ => Vec::new(),
    }
}

/// A string, or a number written as one.
fn text(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

/// `"1"`, `1` and `true` are true.
fn flag(value: Option<&Value>) -> bool {
    match value {
        Some(Value::String(text)) => text == "1",
        Some(Value::Number(number)) => number.as_u64() == Some(1),
        Some(Value::Bool(flag)) => *flag,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn object_and_array_lists_read_the_same() {
        let keyed = json!({
            "savefiles": {
                "10": {"root": "b", "path": "p", "recursive": 1},
                "2": {"root": "a", "pattern": "*.sav", "platforms": {"1": "Windows"}},
                "x": {"root": "c", "recursive": true},
                "3": "not an object",
                "4": {"path": "no root"},
            },
            "rootoverrides": {"1": {"root": "a", "os": "Linux", "pathtransforms": {"0": {"find": "f"}}}},
        });
        let listed = json!({
            "savefiles": [
                {"root": "a", "pattern": "*.sav", "platforms": ["Windows"]},
                {"root": "b", "path": "p", "recursive": "1"},
                {"root": "c", "recursive": true},
            ],
            "rootoverrides": [{"root": "a", "os": "Linux", "pathtransforms": [{"find": "f"}]}],
        });
        let ufs = parse(&keyed);
        assert_eq!(ufs, parse(&listed));
        let roots: Vec<&str> = ufs.savefiles.iter().map(|s| s.root.as_str()).collect();
        assert_eq!(roots, ["a", "b", "c"]);
        assert_eq!(ufs.savefiles[0].platforms, ["Windows"]);
        assert_eq!(ufs.savefiles[0].path, "");
        let recursive: Vec<bool> = ufs.savefiles.iter().map(|s| s.recursive).collect();
        assert_eq!(recursive, [false, true, true]);
        assert_eq!(
            ufs.overrides[0].transforms,
            [("f".to_owned(), String::new())]
        );
    }

    #[test]
    fn the_library_logo_file_is_read_from_the_app_info() {
        let both = json!({
            "image": {"english": "abc/logo.png", "japanese": "def/logo_japanese.png"},
            "image2x": {"english": "abc/logo_2x.png", "japanese": "def/logo_japanese_2x.png"},
        });
        assert_eq!(logo_file(Some(&both)).as_deref(), Some("abc/logo_2x.png"));
        let small_language = json!({"image": {"schinese": "abc/logo_schinese.png"}});
        assert_eq!(
            logo_file(Some(&small_language)).as_deref(),
            Some("abc/logo_schinese.png")
        );
        let flat = json!({"image": {"english": "logo_2x.png"}});
        assert_eq!(logo_file(Some(&flat)).as_deref(), Some("logo_2x.png"));
        let unsafe_path = json!({"image2x": {"english": "../x/logo_2x.png"}});
        assert_eq!(logo_file(Some(&unsafe_path)), None);
        assert_eq!(logo_file(Some(&json!({"other": 1}))), None);
        assert_eq!(logo_file(None), None);
    }

    #[test]
    fn only_the_cloud_rules_and_the_common_logo_are_kept() {
        let raw = json!({
            "appid": "4150720",
            "common": {
                "name": "PUKEY GODDESS SHOT TRICK",
                "library_assets_full": {
                    "library_logo": {"image2x": {"english": "abc/logo_2x.png"}},
                    "library_capsule": {"image": {"english": "def/capsule.jpg"}},
                },
            },
            "depots": {"1": {"name": "depot"}},
            "ufs": {"savefiles": {"0": {"root": "WinAppDataLocalLow", "path": "x/"}}},
        });
        let summary = kept(&raw);
        let json = serde_json::to_string(&summary).unwrap();
        assert!(
            json.contains("abc/logo_2x.png") && json.contains("ufs"),
            "{json}"
        );
        for dropped in ["depots", "capsule", "PUKEY", "appid"] {
            assert!(!json.contains(dropped), "{dropped}: {json}");
        }
        let info = app_info(&summary).unwrap();
        assert_eq!(info.library_logo.as_deref(), Some("abc/logo_2x.png"));
        assert_eq!(info.ufs.unwrap().savefiles.len(), 1);

        // A `library_assets_full` outside `common` is not where PICS puts it.
        let misplaced =
            json!({"library_assets_full": {"library_logo": {"image": {"english": "x.png"}}}});
        assert!(app_info(&kept(&misplaced)).is_none());
        assert!(app_info(&kept(&json!({"ufs": "weird"}))).is_none());
    }

    #[test]
    fn only_one_means_recursive() {
        for (value, expected) in [
            (json!("1"), true),
            (json!(1), true),
            (json!(true), true),
            (json!("0"), false),
            (json!("true"), false),
            (json!(0), false),
            (json!(null), false),
        ] {
            assert_eq!(flag(Some(&value)), expected, "{value}");
        }
    }
}
