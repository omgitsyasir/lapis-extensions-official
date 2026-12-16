//! `just docs-check`: compares `docs/reference/` with the code surface of every extension.
//! Offline; non-blocking until P2 (see `docs/reference/README.md`).

mod check;
mod docs;
mod extract;
mod scan;

#[cfg(test)]
mod orphans;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "usage: docs-check [--root <path>] [--list]";

/// The extension folders under `<root>/extensions` that hold a `Cargo.toml`, sorted.
fn extension_dirs(root: &Path) -> Result<Vec<String>, String> {
    let dir = root.join("extensions");
    let listing = fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut names = Vec::new();
    for entry in listing {
        let path = entry.map_err(|e| format!("{}: {e}", dir.display()))?.path();
        if path.join("Cargo.toml").is_file() {
            if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                names.push(name.to_owned());
            }
        }
    }
    names.sort();
    Ok(names)
}

/// Exit 0: no problems; 1: problems; 2: the surface or docs could not be read.
fn run(root: &Path, list: bool) -> Result<bool, String> {
    let mut all = Vec::new();
    for name in extension_dirs(root)? {
        all.push((extract::extension(root, &name)?, name));
    }
    if list {
        let mut lines: Vec<String> = all
            .iter()
            .flat_map(|(surfaces, _)| surfaces)
            .map(|s| format!("{}\t{}\t{}\t{}", s.extension, s.category, s.token, s.source))
            .collect();
        lines.sort();
        lines.iter().for_each(|line| println!("{line}"));
        return Ok(true);
    }
    let index = fs::read_to_string(root.join("docs/reference/README.md")).ok();
    let mut problems = Vec::new();
    if index.is_none() {
        problems.push("missing docs/reference/README.md".to_owned());
    }
    let mut count = 0;
    for (surfaces, name) in &all {
        let entries = docs::read_extension_docs(root, name)?;
        count += surfaces.len();
        problems.extend(check::check(name, surfaces, &entries, index.as_deref()));
    }
    problems.iter().for_each(|p| println!("{p}"));
    println!("docs-check: {count} surfaces, {} problems", problems.len());
    if !problems.is_empty() {
        println!("docs-check is non-blocking until P2 (see docs/reference/README.md)");
    }
    Ok(problems.is_empty())
}

fn main() -> ExitCode {
    let mut root: Option<PathBuf> = None;
    let mut list = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match (arg.as_str(), root.is_some()) {
            ("--list", _) => list = true,
            ("--root", false) => match args.next() {
                Some(path) => root = Some(PathBuf::from(path)),
                None => {
                    eprintln!("{USAGE}");
                    return ExitCode::from(2);
                }
            },
            _ => {
                eprintln!("{USAGE}");
                return ExitCode::from(2);
            }
        }
    }
    let root = root.unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(".."));
    let root = match root.canonicalize() {
        Ok(root) => root,
        Err(e) => {
            eprintln!(
                "docs-check: cannot open the repo root {}: {e}",
                root.display()
            );
            return ExitCode::from(2);
        }
    };
    match run(&root, list) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("docs-check: {e}");
            ExitCode::from(2)
        }
    }
}
