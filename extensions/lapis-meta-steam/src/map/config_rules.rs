//! The host's checks for one config path rule, so that a hint is never sent only to be dropped.
//!
//! A mirror of lapis-core v0.1.0-beta.10: `crates/lapis-engine/src/config_rules.rs`
//! (`check_config_paths`), `rule_pattern.rs` (`check_pattern`, `is_anchor`), `refresh_wide.rs`
//! (`too_wide`, shared with the save half in `save_rules.rs`, anchors judged by the folder they
//! stand for as in `wide_anchor.rs`), `refresh_hints.rs` (the relative-path rule of a hint) and
//! `lapis-domain/src/config_path.rs` (`pattern_folder_rule`). Keep them in step at a core bump.

use crate::description::ConfigRule;

use super::save_rules::too_wide_path;

/// The most config path hints one description carries.
pub(crate) const MAX_HINTS: usize = 32;
const MAX_PATTERN_CHARS: usize = 1024;

/// Whether the host would take the rule as a config path.
pub(crate) fn acceptable(rule: &ConfigRule) -> bool {
    let path = rule.path.as_str();
    if !check_pattern(path) || !relative(path) {
        return false;
    }
    if rule.snapshot && wild_folder(path) {
        return false;
    }
    let (folder, mut include) = pattern_folder(path);
    // A file name that is all wildcard names every file, as the folder itself does.
    include.retain(|p| !p.chars().all(|c| c == '*'));
    !too_wide_path(&folder, include.is_empty())
}

/// What the host asks of every hint, as of `savePaths`: nothing fixed, nothing climbing.
fn relative(path: &str) -> bool {
    let climbs = path.split(['/', '\\']).any(|s| s == "..");
    !path.starts_with(['/', '\\']) && !path.contains(':') && !climbs
}

fn segments(path: &str) -> Vec<&str> {
    path.split(['/', '\\']).collect()
}

fn has_wildcard(segment: &str) -> bool {
    segment.contains(['*', '?'])
}

/// Whether `path` names files from a fixed start, without store variables.
fn check_pattern(path: &str) -> bool {
    if path.trim().is_empty() || path.chars().count() > MAX_PATTERN_CHARS {
        return false;
    }
    if path.contains('\0') || path.contains("{Store") {
        return false;
    }
    let segments = segments(path);
    let Some((first, rest)) = segments.split_first() else {
        return false;
    };
    if has_wildcard(first) || !is_anchor(first) {
        return false;
    }
    if rest.last().is_none_or(|last| last.is_empty()) {
        return false;
    }
    rest.iter()
        .all(|s| !s.is_empty() && *s != "." && *s != ".." && !s.contains("**"))
}

/// `{InstallDir}`, `%VAR%`, `~`, `$VAR`, `${VAR}`, a drive (`C:`) or the root (empty).
fn is_anchor(first: &str) -> bool {
    let bytes = first.as_bytes();
    let drive = bytes.len() == 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
    let percent = first.len() > 2 && first.starts_with('%') && first.ends_with('%');
    let percent = percent && first.matches('%').count() == 2;
    let dollar = first.len() > 1 && first.starts_with('$');
    first.is_empty() || first == "~" || first == "{InstallDir}" || percent || dollar || drive
}

/// Whether a segment before the file name has a wildcard.
fn wild_folder(path: &str) -> bool {
    let segments = segments(path);
    let folders = segments.len().saturating_sub(1);
    segments[..folders].iter().any(|s| has_wildcard(s))
}

/// The folder a pattern searches and the file patterns it takes there, as the host's
/// `pattern_folder_rule`: a wildcard before the file name makes it the whole folder above.
fn pattern_folder(path: &str) -> (String, Vec<String>) {
    let segments = segments(path);
    let last = segments.len().saturating_sub(1);
    let first_wild = segments.iter().position(|s| has_wildcard(s));
    match first_wild {
        Some(index) if index < last => (segments[..index].join("/"), Vec::new()),
        _ => (
            segments[..last].join("/"),
            segments
                .get(last)
                .map(|s| (*s).to_owned())
                .into_iter()
                .collect(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(path: &str) -> bool {
        acceptable(&ConfigRule {
            path: path.to_owned(),
            snapshot: false,
        })
    }

    #[test]
    fn anchors() {
        for good in [
            "{InstallDir}/settings.ini",
            "%LOCALAPPDATA%/Synth/*.cfg",
            "~/.synth/Prefs.conf",
            "$XDG_CONFIG_HOME/synth/user.cfg",
            "${HOME}/.synth/user.cfg",
        ] {
            assert!(ok(good), "{good}");
        }
        for bad in [
            "Synth/settings.ini",
            "%APP%DATA%/Synth/x.ini",
            "*/Synth/x.ini",
            "{installdir}/settings.ini",
            "{GameDir}/settings.ini",
            // Anchors the host takes, refused by the relative-path rule of `savePaths`.
            "C:/Synth/x.ini",
            "/etc/synth/x.ini",
        ] {
            assert!(!ok(bad), "{bad}");
        }
    }

    #[test]
    fn shape() {
        for bad in [
            "",
            "   ",
            "%APPDATA%/Synth/**/x.ini",
            "%APPDATA%/Synth//x.ini",
            "%APPDATA%/Synth/./x.ini",
            "%APPDATA%/Synth/../x.ini",
            "%APPDATA%/Synth/",
            "%APPDATA%",
            "%APPDATA%/Synth/{StoreUserId}/x.ini",
            "%APPDATA%/Synth/x\0.ini",
        ] {
            assert!(!ok(bad), "{bad:?}");
        }
        let long = format!("%APPDATA%/Synth/{}", "a".repeat(1008));
        assert_eq!(long.chars().count(), 1024);
        assert!(ok(&long));
        assert!(!ok(&format!("{long}a")));
    }

    #[test]
    fn a_snapshot_has_wildcards_in_the_file_name_only() {
        let rule = |path: &str, snapshot| ConfigRule {
            path: path.to_owned(),
            snapshot,
        };
        assert!(acceptable(&rule("%APPDATA%/Synth/*.ini", true)));
        assert!(acceptable(&rule("%APPDATA%/Synth/P*/x.ini", false)));
        assert!(!acceptable(&rule("%APPDATA%/Synth/P*/x.ini", true)));
    }

    #[test]
    fn too_wide() {
        for wide in [
            "%APPDATA%/x.ini",
            "%LOCALLOW%/x.ini",
            "%SAVEDGAMES%/x.ini",
            "%PROGRAMDATA%/x.ini",
            "%PUBLIC%/x.ini",
            "%DOCUMENTS%/x.ini",
            "$XDG_CONFIG_HOME/x.ini",
            "~/x.ini",
            "%DOCUMENTS%/My Games/x.ini",
            "%documents%/my games/x.ini",
            "%USERPROFILE%/Documents/My Games/x.ini",
            // Normalised as the host does: trailing dots and spaces, OneDrive, empty segments.
            "%DOCUMENTS%/My Games./x.ini",
            "%USERPROFILE%/OneDrive/Documents/My Games/x.ini",
            "%USERPROFILE%/OneDrive - Work/Documents/My Games/x.ini",
            "%PUBLIC%/Documents/x.ini",
            "$XDG_STATE_HOME/x.ini",
            "${XDG_CACHE_HOME}/x.ini",
            "{InstallDir}/*",
            "%APPDATA%/Synth*/x.ini",
        ] {
            assert!(!ok(wide), "{wide}");
        }
        for fine in [
            "{InstallDir}/settings.ini",
            "%DOCUMENTS%/My Games/Synth/x.ini",
            "%APPDATA%/Synth/*",
        ] {
            assert!(ok(fine), "{fine}");
        }
    }
}
