//! Steam's UFS (Steam Cloud) rules as portable save path rules, in the tokens lapis-core's
//! `lapis-saves` (v0.1.0-beta.10) expands. Whatever cannot be said truthfully is left out and
//! counted; nothing the host would refuse is kept.

use crate::description::SavePath;
use crate::steam::appinfo::{RootOverride, SaveFile, Ufs};

use super::save_rules::{self, MAX_PATTERNS};

/// The most rules the host takes.
const MAX_RULES: usize = 256;
const MAX_PATTERN_CHARS: usize = 255;

/// A set of OSes: bits for windows, linux and macos, in that order.
pub(crate) type Os = u8;
pub(crate) const WINDOWS: Os = 1;
pub(crate) const LINUX: Os = 2;
pub(crate) const MACOS: Os = 4;
pub(crate) const ALL: Os = WINDOWS | LINUX | MACOS;

pub(crate) struct Hints {
    pub rules: Vec<SavePath>,
    /// How many of Steam's locations could not be passed on.
    pub left_out: usize,
}

/// The rules for every save file of `ufs`, in order: each save file's own rule, then those its
/// root overrides give.
pub(crate) fn build(ufs: &Ufs) -> Hints {
    let mut built = Vec::new();
    let mut left_out = 0;
    for file in &ufs.savefiles {
        match rules_of(file, &ufs.overrides) {
            Some(variants) => variants.into_iter().for_each(|variant| match variant {
                Some(rule) if save_rules::acceptable(&rule) => built.push(rule),
                // Refused by the host's Rules, or not expressible at all.
                _ => left_out += 1,
            }),
            None => left_out += 1,
        }
    }
    let mut rules = merge(built);
    if rules.len() > MAX_RULES {
        left_out += rules.len() - MAX_RULES;
        rules.truncate(MAX_RULES);
    }
    Hints { rules, left_out }
}

/// Where the engine finds a UFS root, and on which OSes it means anything there.
fn root(name: &str) -> Option<(&'static str, Os)> {
    let roots = [
        ("gameinstall", "{InstallDir}", ALL),
        ("WinMyDocuments", "%DOCUMENTS%", WINDOWS),
        ("WinAppDataRoaming", "%APPDATA%", WINDOWS),
        ("WinAppDataLocal", "%LOCALAPPDATA%", WINDOWS),
        ("WinAppDataLocalLow", "%LOCALLOW%", WINDOWS),
        ("WinSavedGames", "%SAVEDGAMES%", WINDOWS),
        ("LinuxHome", "~", LINUX),
        ("LinuxXdgDataHome", "$XDG_DATA_HOME", LINUX),
        ("LinuxXdgConfigHome", "$XDG_CONFIG_HOME", LINUX),
    ];
    // MacHome, MacAppSupport, MacDocuments: lapis-saves (beta.8) expands no home variable on
    // macOS. Other roots (SteamCloudDocuments, AndroidExternalData, ...) have no token at all.
    let found = roots
        .iter()
        .find(|(ufs, ..)| ufs.eq_ignore_ascii_case(name));
    found.map(|(_, anchor, os)| (*anchor, *os))
}

fn os_named(name: &str) -> Os {
    match name.to_ascii_lowercase().as_str() {
        "windows" => WINDOWS,
        "linux" => LINUX,
        "macos" => MACOS,
        "all" => ALL,
        _ => 0,
    }
}

/// One entry per rule the save file should give, `None` for one that cannot be made; `None`
/// for the whole save file when nothing can be said about it.
pub(crate) fn rules_of(
    file: &SaveFile,
    overrides: &[RootOverride],
) -> Option<Vec<Option<SavePath>>> {
    let pattern = file.pattern.as_deref().filter(|p| pattern_is_valid(p))?;
    let platforms = match file.platforms.is_empty() {
        true => ALL,
        false => file
            .platforms
            .iter()
            .map(|p| os_named(p))
            .fold(0, |a, b| a | b),
    };
    if platforms == 0 {
        // Only platforms that are none of ours.
        return None;
    }
    let mut variants = Vec::new();
    let mut taken: Os = 0;
    let mine = overrides
        .iter()
        .filter(|o| o.root.eq_ignore_ascii_case(&file.root));
    for over in mine {
        let os = os_named(&over.os);
        if os == 0 || os == ALL {
            continue;
        }
        let set = match over.oscompare.as_deref() {
            None | Some("=") => os,
            Some("!=") => ALL & !os,
            // We cannot tell where its saves are.
            Some(_) => return None,
        };
        let wanted = set & !taken & platforms;
        taken |= set;
        if wanted != 0 {
            let target = over.useinstead.as_deref().unwrap_or(&file.root);
            let path = overridden(&file.path, over);
            variants.push(path.and_then(|p| rule(target, &p, wanted, pattern, file.recursive)));
        }
    }
    let wanted = platforms & !taken;
    if wanted != 0 {
        variants.insert(
            0,
            rule(&file.root, &file.path, wanted, pattern, file.recursive),
        );
    }
    Some(variants)
}

/// A pattern names files in one folder, without tokens.
fn pattern_is_valid(pattern: &str) -> bool {
    !pattern.is_empty()
        && pattern.chars().count() <= MAX_PATTERN_CHARS
        && !pattern.contains(['/', '\\', '{', '}'])
}

/// The relative path an override gives; `None` when it is too complex to follow.
fn overridden(path: &str, over: &RootOverride) -> Option<String> {
    let path = segments(path);
    match (&over.addpath, over.transforms.is_empty()) {
        // addpath and pathtransforms together: their order is not documented.
        (Some(_), false) => None,
        (Some(add), true) => Some(join(&segments(add), &path)),
        (None, false) => {
            let mut rewritten = path.clone();
            for (find, replace) in &over.transforms {
                let find = segments(find);
                if find.is_empty() {
                    // A transform of everything: what it means is not documented.
                    return None;
                }
                let rest = match path.strip_prefix(&find) {
                    Some("") => "",
                    Some(rest) => match rest.strip_prefix('/') {
                        Some(rest) => rest,
                        None => continue,
                    },
                    None => continue,
                };
                rewritten = join(&segments(replace), rest);
                break;
            }
            Some(rewritten)
        }
        (None, true) => Some(path),
    }
}

/// `/`-separated, without empty segments (so no leading, trailing or double slashes).
fn segments(path: &str) -> String {
    let path = path.replace('\\', "/");
    let parts: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    parts.join("/")
}

fn join(head: &str, tail: &str) -> String {
    match (head.is_empty(), tail.is_empty()) {
        (true, _) => tail.to_owned(),
        (_, true) => head.to_owned(),
        _ => format!("{head}/{tail}"),
    }
}

/// The rule for `relative` below the root `root_name`, for the OSes of `wanted` that root
/// is on; `None` when it cannot be made.
fn rule(
    root_name: &str,
    relative: &str,
    wanted: Os,
    pattern: &str,
    recursive: bool,
) -> Option<SavePath> {
    let (anchor, root_os) = root(root_name)?;
    let os = wanted & root_os;
    if os == 0 {
        return None;
    }
    let relative = segments(relative);
    let dotted = relative.split('/').any(|s| s == "." || s == "..");
    let odd = relative.contains([':', '%', '*', '?']) || relative.chars().any(char::is_control);
    if dotted || odd {
        return None;
    }
    let relative = relative
        .replace("{64BitSteamID}", "{StoreUserId}")
        .replace("{Steam3AccountID}", "{StoreAccountId}");
    let plain = relative
        .replace("{StoreUserId}", "")
        .replace("{StoreAccountId}", "");
    if plain.contains(['{', '}']) {
        // A token the engine does not know.
        return None;
    }
    let store = (plain.len() != relative.len()).then_some("steam");
    Some(SavePath {
        path: join(anchor, &relative),
        os: os_names(os),
        include: vec![pattern.to_owned()],
        recursive,
        store,
    })
}

/// Empty for all three.
fn os_names(os: Os) -> Vec<&'static str> {
    if os == ALL {
        return Vec::new();
    }
    let names = [(WINDOWS, "windows"), (LINUX, "linux"), (MACOS, "macos")];
    names
        .iter()
        .filter(|(bit, _)| os & bit != 0)
        .map(|(_, name)| *name)
        .collect()
}

/// Rules for the same folder, OSes, depth and store become one, in first-seen order, as long
/// as the patterns fit.
fn merge(rules: Vec<SavePath>) -> Vec<SavePath> {
    let mut merged: Vec<SavePath> = Vec::new();
    for rule in rules {
        let same = |m: &SavePath| {
            m.path == rule.path
                && m.os == rule.os
                && m.recursive == rule.recursive
                && m.store == rule.store
        };
        let new: Vec<&String> = rule.include.iter().collect();
        let fits = |m: &&mut SavePath| {
            let added = new.iter().filter(|p| !m.include.contains(p)).count();
            same(m) && m.include.len() + added <= MAX_PATTERNS
        };
        match merged.iter_mut().find(fits) {
            Some(into) => {
                for pattern in &rule.include {
                    if !into.include.contains(pattern) {
                        into.include.push(pattern.clone());
                    }
                }
            }
            None => merged.push(rule),
        }
    }
    merged
}

#[cfg(test)]
#[path = "save_paths_tests.rs"]
mod tests;
