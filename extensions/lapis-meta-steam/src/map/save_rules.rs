//! The host's Rules for one save path, so that a hint never gets a description refused.
//!
//! A mirror of lapis-core v0.1.0-beta.6: `crates/lapis-engine/src/editing.rs`
//! (`check_save_paths`), `refresh_check.rs` (`check_rules`), `refresh_wide.rs` (`too_wide`) and
//! `lapis-domain/src/save_path.rs` (`include_is_valid`). Keep them in step at a core bump.

use crate::description::SavePath;

/// The most patterns one rule may include.
pub(crate) const MAX_PATTERNS: usize = 64;
const MAX_PATTERN_CHARS: usize = 255;

/// Folders that hold far more than one game's saves, below whatever anchors a save rule.
const TOO_WIDE: &[&str] = &[
    "",
    "appdata",
    "appdata/roaming",
    "appdata/local",
    "appdata/locallow",
    "documents",
    "documents/my games",
    "saved games",
    "desktop",
    "downloads",
    "pictures",
    "videos",
    "music",
    "movies",
    ".config",
    ".local",
    ".local/share",
];

/// Whether the host would take the rule.
pub(crate) fn acceptable(rule: &SavePath) -> bool {
    let path = rule.path.as_str();
    let climbs = path.split(['/', '\\']).any(|s| s == "..");
    let fixed = path.starts_with(['/', '\\']) || path.contains(':') || climbs;
    let wildcard = path.contains(['*', '?']);
    let store = rule.store.is_none_or(is_platform);
    !path.trim().is_empty()
        && !fixed
        && !wildcard
        && store
        && include_is_valid(&rule.include)
        && !too_wide(rule)
}

fn include_is_valid(include: &[String]) -> bool {
    let names_files = |p: &String| {
        !p.is_empty()
            && !p.contains(['/', '\\'])
            && !p.contains("{Store")
            && p.chars().count() <= MAX_PATTERN_CHARS
    };
    include.len() <= MAX_PATTERNS && include.iter().all(names_files)
}

fn is_platform(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// Whether the rule would take in much more than one game keeps.
fn too_wide(rule: &SavePath) -> bool {
    let path = rule.path.as_str();
    // A short name (`DOCUME~1`) can stand for any folder, a shared one among them.
    if path.split(['/', '\\']).any(is_short_name) {
        return true;
    }
    let (below, install) = below_anchor(path);
    // Windows drops trailing dots and spaces, so `Documents.` is `Documents`.
    let mut segments: Vec<String> = below
        .split(['/', '\\'])
        .map(|s| s.trim_end_matches(['.', ' ']).to_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    // OneDrive holds the profile's folders over again.
    let cloud = |s: &String| s == "onedrive" || s.starts_with("onedrive - ");
    if !install && segments.first().is_some_and(cloud) {
        segments.remove(0);
    }
    let below = segments.join("/");
    if install && below.is_empty() {
        return rule.include.is_empty();
    }
    TOO_WIDE.contains(&below.as_str())
}

/// Whether Windows could read `segment` as the 8.3 form of another name.
fn is_short_name(segment: &str) -> bool {
    let segment = segment.trim_end_matches(['.', ' ']);
    let stem = segment.split('.').next().unwrap_or_default();
    let numbered = stem.rsplit_once('~').is_some_and(|(name, number)| {
        !name.is_empty() && !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())
    });
    numbered && stem.chars().count() <= 8
}

/// What follows the anchor of a save path, and whether that is inside the install folder.
fn below_anchor(path: &str) -> (&str, bool) {
    const INSTALL: &str = "{InstallDir}";
    let head = path.get(..INSTALL.len());
    if head.is_some_and(|h| h.eq_ignore_ascii_case(INSTALL)) {
        return (&path[INSTALL.len()..], true);
    }
    if let Some(end) = path.strip_prefix('%').and_then(|rest| rest.find('%')) {
        return (&path[end + 2..], false);
    }
    if path.starts_with(['~', '$']) {
        let end = path.find(['/', '\\']).unwrap_or(path.len());
        return (&path[end..], false);
    }
    // A relative path starts in the install folder.
    (path, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(path: &str, include: &[&str]) -> SavePath {
        SavePath {
            path: path.to_owned(),
            os: Vec::new(),
            include: include.iter().map(|p| (*p).to_owned()).collect(),
            recursive: false,
            store: None,
        }
    }

    fn ok(path: &str) -> bool {
        acceptable(&rule(path, &["*.sav"]))
    }

    #[test]
    fn shared_folders_are_too_wide() {
        for wide in [
            "%APPDATA%",
            "%USERPROFILE%/AppData/Roaming",
            "%USERPROFILE%/appdata/LOCALLOW",
            "%USERPROFILE%/Documents/My Games",
            "%DOCUMENTS%",
            "%USERPROFILE%/Documents./",
            "%USERPROFILE%/OneDrive/Documents",
            "%USERPROFILE%/OneDrive - Work/Desktop",
            "%SAVEDGAMES%",
            "~",
            "~/.local/share",
            "~/.config",
            "$XDG_DATA_HOME",
            "$HOME/Downloads",
            "%USERPROFILE%/Music",
            "~/Movies",
            "%APPDATA%/DOCUME~1/Game",
        ] {
            assert!(!ok(wide), "{wide}");
        }
        for narrow in [
            "%APPDATA%/Game",
            "%DOCUMENTS%/My Games/Game",
            // As in the host: below `%DOCUMENTS%` the list knows no `my games`.
            "%DOCUMENTS%/My Games",
            "~/.local/share/Game",
            "$XDG_DATA_HOME/Game",
            "{InstallDir}/Saves",
            "{InstallDir}/OneDrive",
        ] {
            assert!(ok(narrow), "{narrow}");
        }
    }

    #[test]
    fn the_install_folder_alone_needs_patterns() {
        assert!(ok("{InstallDir}"));
        assert!(!acceptable(&rule("{InstallDir}", &[])));
        assert!(!acceptable(&rule("{installdir}/", &[])));
    }

    #[test]
    fn fixed_and_climbing_paths_are_refused() {
        for bad in [
            "/home/x/Game",
            "\\\\server\\share\\Game",
            "C:/Game",
            "%APPDATA%/../Game",
            "%APPDATA%\\..\\Game",
            "%APPDATA%/G*",
            "%APPDATA%/G?",
            "   ",
        ] {
            assert!(!ok(bad), "{bad}");
        }
    }

    #[test]
    fn patterns_name_files_only() {
        let many: Vec<String> = (0..65).map(|n| format!("{n}.sav")).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        assert!(acceptable(&rule("%APPDATA%/Game", &many[..64])));
        assert!(!acceptable(&rule("%APPDATA%/Game", &many)));
        let long = "a".repeat(256);
        assert!(!acceptable(&rule("%APPDATA%/Game", &[&long])));
        assert!(acceptable(&rule("%APPDATA%/Game", &[&long[..255]])));
        for bad in ["", "sub/x", "sub\\x", "{StoreUserId}.sav"] {
            assert!(!acceptable(&rule("%APPDATA%/Game", &[bad])), "{bad}");
        }
    }

    #[test]
    fn a_store_is_a_plain_name() {
        let mut steam = rule("%APPDATA%/Game/{StoreUserId}", &["*"]);
        steam.store = Some("steam");
        assert!(acceptable(&steam));
        steam.store = Some("st eam");
        assert!(!acceptable(&steam));
        steam.store = Some("");
        assert!(!acceptable(&steam));
    }
}
