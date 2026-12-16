//! The orphan-module check, run by `cargo test` (so by `just verify`): every `.rs` file under
//! `<crate>/src` of each `extensions/*`, `tools/*` and `shared/*` crate (a folder with a
//! `Cargo.toml`) must be reached by a `mod` declaration from a crate root. Cfg-gated `mod`
//! items count as reached. A light lexer, not a Rust parser: it skips comments, strings, chars.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Component, Path, PathBuf};

/// What one crate's walk found.
pub(crate) struct Report {
    pub(crate) reached: Vec<PathBuf>,
    /// Crate-relative paths with `/`, sorted.
    pub(crate) orphans: Vec<String>,
}

#[path = "orphans_lex.rs"]
mod lex;

use lex::{mod_decls, ModDecl};

/// Sorted subfolders of `root/extensions`, `root/tools` and `root/shared` that hold a Cargo.toml.
pub(crate) fn crate_dirs(root: &Path) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    for parent in ["extensions", "tools", "shared"] {
        let Ok(listing) = fs::read_dir(root.join(parent)) else {
            continue;
        };
        for entry in listing.flatten() {
            let path = entry.path();
            if path.join("Cargo.toml").is_file() {
                dirs.push(path);
            }
        }
    }
    dirs.sort();
    dirs
}

/// Walks the crate in `dir` from its roots and reports the `.rs` files under `src` not reached.
pub(crate) fn check_crate(dir: &Path) -> Result<Report, String> {
    let dir = &normalize(dir);
    let src = dir.join("src");
    let mut all = Vec::new();
    collect_rs(&src, &mut all)?;
    let mut work: Vec<(PathBuf, bool)> = roots(dir)?.into_iter().map(|p| (p, true)).collect();
    let mut visited = BTreeSet::new();
    while let Some((file, mod_rs)) = work.pop() {
        if !visited.insert(file.clone()) {
            continue;
        }
        let text = fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        for decl in mod_decls(&text) {
            if let Some(found) = resolve(&file, mod_rs, &decl) {
                // rustc treats every `#[path]` file like a `mod.rs` file.
                let child_mod_rs =
                    decl.path_attr.is_some() || found.file_name() == Some("mod.rs".as_ref());
                work.push((found, child_mod_rs));
            }
        }
    }
    let mut orphans: Vec<String> = all
        .iter()
        .filter(|p| !visited.contains(*p))
        .map(|p| relative(dir, p))
        .collect();
    orphans.sort();
    Ok(Report {
        reached: visited.into_iter().collect(),
        orphans,
    })
}

fn relative(dir: &Path, path: &Path) -> String {
    let rel = path.strip_prefix(dir).unwrap_or(path);
    rel.components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

fn collect_rs(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let Ok(listing) = fs::read_dir(dir) else {
        return Ok(());
    };
    for entry in listing {
        let path = entry.map_err(|e| format!("{}: {e}", dir.display()))?.path();
        if path.is_dir() {
            collect_rs(&path, out)?;
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(normalize(&path));
        }
    }
    Ok(())
}

/// src/lib.rs, src/main.rs, src/bin/*.rs, src/bin/*/main.rs and `path` values of [lib]/[[bin]].
fn roots(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let src = dir.join("src");
    let mut roots = vec![src.join("lib.rs"), src.join("main.rs")];
    if let Ok(listing) = fs::read_dir(src.join("bin")) {
        for entry in listing.flatten() {
            let path = entry.path();
            roots.push(if path.is_dir() {
                path.join("main.rs")
            } else {
                path
            });
        }
    }
    let manifest = dir.join("Cargo.toml");
    let toml = fs::read_to_string(&manifest).map_err(|e| format!("{}: {e}", manifest.display()))?;
    let mut target_section = false;
    for line in toml.lines().map(str::trim) {
        if line.starts_with('[') {
            target_section = line == "[lib]" || line == "[[bin]]";
        } else if let Some(value) = line.strip_prefix("path").map(str::trim_start) {
            if let (true, Some(value)) = (target_section, value.strip_prefix('=')) {
                roots.push(dir.join(value.trim().trim_matches('"')));
            }
        }
    }
    let mut roots: Vec<PathBuf> = roots
        .into_iter()
        .filter(|p| p.is_file() && p.extension().is_some_and(|e| e == "rs"))
        .map(|p| normalize(&p))
        .collect();
    roots.sort();
    roots.dedup();
    Ok(roots)
}

/// The file a declaration in `file` names (Rust Reference, Modules / the `path` attribute).
fn resolve(file: &Path, mod_rs: bool, decl: &ModDecl) -> Option<PathBuf> {
    let parent = file.parent()?;
    let own = || {
        if mod_rs {
            parent.to_path_buf()
        } else {
            parent.join(file.file_stem().unwrap_or_default())
        }
    };
    let candidates = match &decl.path_attr {
        Some(p) if decl.inline.is_empty() => vec![parent.join(p)],
        Some(p) => vec![decl.inline.iter().fold(own(), |b, m| b.join(m)).join(p)],
        None => {
            let base = decl.inline.iter().fold(own(), |b, m| b.join(m));
            vec![
                base.join(format!("{}.rs", decl.name)),
                base.join(&decl.name).join("mod.rs"),
            ]
        }
    };
    candidates
        .into_iter()
        .map(|p| normalize(&p))
        .find(|p| p.is_file())
}

/// Lexically removes `.` and `..` so the same file always has the same path.
fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir if out.file_name().is_some() => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

#[cfg(test)]
#[path = "orphans_tests.rs"]
mod tests;
