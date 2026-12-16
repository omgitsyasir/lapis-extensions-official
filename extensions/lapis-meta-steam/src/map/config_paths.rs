//! Config path hints from Steam's UFS (Steam Cloud) rules: the synced files whose names look
//! like config files, as P3-core-04 `configPathHints` for the OS the program runs on.
//!
//! The same files stay in `savePaths` (see `save_paths.rs`), so every hint has
//! `snapshot: false`: the host's snapshots do not de-duplicate a file both rules name. Steam has
//! no config category; the hint is only a suggestion the player may take.

use std::collections::HashSet;

use crate::description::{ConfigPathHint, ConfigRule, SavePath};
use crate::steam::appinfo::Ufs;

use super::config_rules::{self, MAX_HINTS};
use super::save_paths::{rules_of, Os, LINUX, MACOS, WINDOWS};

/// File extensions (lower case) that mark a config file. Not json, xml, toml or dat: games
/// keep save data in those as well.
const CONFIG_EXTENSIONS: &[&str] = &["ini", "cfg", "conf", "config", "prefs"];
/// Words (lower case) in a file pattern that mark a config file.
const CONFIG_WORDS: &[&str] = &["config", "setting", "option", "pref", "keybind"];

/// Why the host suggests the rule, shown to the player.
pub(crate) const REASON: &str = "Steam Cloud syncs this file and its name looks like a config file";

pub(crate) struct ConfigHints {
    pub hints: Vec<ConfigPathHint>,
    /// How many of Steam's config-like locations for this OS could not be passed on.
    pub left_out: usize,
}

/// The OS this program runs on; none of ours elsewhere.
pub(crate) fn current_os() -> Os {
    if cfg!(windows) {
        WINDOWS
    } else if cfg!(target_os = "linux") {
        LINUX
    } else if cfg!(target_os = "macos") {
        MACOS
    } else {
        0
    }
}

/// Whether a UFS file pattern names config files: by a literal extension of
/// `CONFIG_EXTENSIONS`, or a word of `CONFIG_WORDS` anywhere in it. The folder never counts.
pub(crate) fn is_config_like(pattern: &str) -> bool {
    let pattern = pattern.to_ascii_lowercase();
    let extension = pattern.rsplit_once('.').map(|(_, e)| e);
    let literal = extension.filter(|e| !e.contains(['*', '?']));
    literal.is_some_and(|e| CONFIG_EXTENSIONS.contains(&e))
        || CONFIG_WORDS.iter().any(|word| pattern.contains(word))
}

/// The config path hints of `ufs` for `os`, in save file order, at most `MAX_HINTS`.
pub(crate) fn build(ufs: &Ufs, os: Os) -> ConfigHints {
    let mut hints = Vec::new();
    let mut seen = HashSet::new();
    let mut left_out = 0;
    for file in &ufs.savefiles {
        let Some(pattern) = file.pattern.as_deref().filter(|p| is_config_like(p)) else {
            continue;
        };
        if file.recursive {
            // A config rule names the files of one folder only.
            left_out += 1;
            continue;
        }
        let Some(variants) = rules_of(file, &ufs.overrides) else {
            left_out += 1;
            continue;
        };
        for variant in variants {
            let Some(rule) = variant else {
                left_out += 1;
                continue;
            };
            if !is_for(&rule, os) {
                continue;
            }
            // A Steam id token: config rules refuse `{StoreUserId}` and `{StoreAccountId}`.
            if rule.store.is_some() {
                left_out += 1;
                continue;
            }
            let rule = ConfigRule {
                path: format!("{}/{pattern}", rule.path),
                snapshot: false,
            };
            if !config_rules::acceptable(&rule) {
                left_out += 1;
            } else if seen.insert(rule.path.clone()) {
                hints.push(ConfigPathHint {
                    rule,
                    reason: REASON,
                });
            }
        }
    }
    if hints.len() > MAX_HINTS {
        left_out += hints.len() - MAX_HINTS;
        hints.truncate(MAX_HINTS);
    }
    ConfigHints { hints, left_out }
}

/// Whether a save rule applies on `os`: one of its OSes, or all three when it names none.
fn is_for(rule: &SavePath, os: Os) -> bool {
    let name = match os {
        WINDOWS => "windows",
        LINUX => "linux",
        MACOS => "macos",
        _ => return false,
    };
    rule.os.is_empty() || rule.os.contains(&name)
}

#[cfg(test)]
#[path = "config_paths_tests.rs"]
mod tests;
