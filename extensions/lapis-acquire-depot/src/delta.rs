//! Delta baseline for updates: read the existing install (never write it), copy the files
//! the new manifests list into the staging folder, and carry over the downloader's
//! `.DepotDownloader/` bookkeeping so `steam-depot-downloader-mod` can verify in place and
//! fetch only changed chunks. Files no longer in any manifest are simply not copied.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::bundle::ManifestBlob;

/// The downloader's bookkeeping folder inside an install.
pub const STATE_DIR: &str = ".DepotDownloader";

/// What a baseline copy did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SeedReport {
    pub copied_files: u64,
    pub copied_bytes: u64,
    pub missing_files: u64,
    pub skipped_unsafe: u64,
}

/// Relative, `/`-separated path with no empty, `.` or `..` parts, no `:` and not absolute.
pub fn safe_relative(raw: &str) -> Option<String> {
    let slashed = raw.replace('\\', "/");
    if slashed.starts_with('/') || slashed.contains(':') {
        return None;
    }
    let mut parts = Vec::new();
    for part in slashed.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            return None;
        }
        parts.push(part);
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// Decrypted file paths of one raw `.manifest` (and its depot key), as the downloader reads
/// them. Returns an empty list when the manifest cannot be parsed or decrypted: the baseline
/// then skips that depot instead of copying unverifiable files.
pub fn manifest_file_list(blob: &ManifestBlob, key: &[u8; 32]) -> Vec<String> {
    manifest_file_list_bytes(&blob.data, key)
}

/// Same as [`manifest_file_list`], from the raw `.manifest` bytes.
pub fn manifest_file_list_bytes(data: &[u8], key: &[u8; 32]) -> Vec<String> {
    let Ok(mut manifest) = steam_depot_downloader_mod::DepotManifest::from_bytes(data) else {
        return Vec::new();
    };
    let key_hex = crate::bundle::hex_key(key);
    if manifest.decrypt_filenames(&key_hex).is_err() {
        return Vec::new();
    }
    manifest
        .files()
        .iter()
        .filter(|file| !file.is_directory() && !file.is_symlink())
        .filter_map(|file| safe_relative(&file.path))
        .collect()
}

/// Copies `listed` files from `existing` into `staging` (only missing destinations are
/// written; existing staging files from an earlier attempt stay), plus the downloader state
/// folder when present. Never follows or copies symlinks.
pub fn seed_baseline(existing: &Path, staging: &Path, listed: &BTreeSet<String>) -> SeedReport {
    let mut report = SeedReport::default();
    let existing_root = existing.to_path_buf();
    let staging_root = staging.to_path_buf();
    for relative in listed {
        let Some(cleaned) = safe_relative(relative) else {
            report.skipped_unsafe += 1;
            continue;
        };
        let source = join_relative(&existing_root, &cleaned);
        let destination = join_relative(&staging_root, &cleaned);
        let Ok(meta) = std::fs::symlink_metadata(&source) else {
            report.missing_files += 1;
            continue;
        };
        if !meta.file_type().is_file() {
            report.missing_files += 1;
            continue;
        }
        if destination.exists() {
            continue;
        }
        if let Some(parent) = destination.parent() {
            if std::fs::create_dir_all(parent).is_err() {
                report.missing_files += 1;
                continue;
            }
        }
        if std::fs::copy(&source, &destination).is_ok() {
            report.copied_files += 1;
            report.copied_bytes = report.copied_bytes.saturating_add(meta.len());
        } else {
            report.missing_files += 1;
        }
    }
    let state_src = existing_root.join(STATE_DIR);
    if state_src.is_dir() {
        let state_dst = staging_root.join(STATE_DIR);
        copy_tree_missing(&state_src, &state_dst, &mut report);
    }
    report
}

fn join_relative(root: &Path, relative: &str) -> PathBuf {
    let mut path = root.to_path_buf();
    for part in relative.split('/') {
        path.push(part);
    }
    path
}

/// Copies regular files from `source` to `target` only where the target does not exist.
fn copy_tree_missing(source: &Path, target: &Path, report: &mut SeedReport) {
    let Ok(entries) = std::fs::read_dir(source) else {
        return;
    };
    if std::fs::create_dir_all(target).is_err() {
        return;
    }
    for entry in entries.flatten() {
        let from = entry.path();
        let to = target.join(entry.file_name());
        let Ok(meta) = std::fs::symlink_metadata(&from) else {
            continue;
        };
        if meta.file_type().is_dir() {
            copy_tree_missing(&from, &to, report);
        } else if meta.file_type().is_file() && !to.exists() && std::fs::copy(&from, &to).is_ok() {
            report.copied_files += 1;
            report.copied_bytes = report.copied_bytes.saturating_add(meta.len());
        }
    }
}

#[cfg(test)]
#[path = "delta_tests.rs"]
mod tests;
