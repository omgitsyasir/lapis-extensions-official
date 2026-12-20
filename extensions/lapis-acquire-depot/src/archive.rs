//! Local archive of Steam manifests and depot keys (port of the Go `internal/archive`
//! local-store parts). Layout under `local_dir`: `index.json`, `apps/<appId>/keys/`,
//! `apps/<appId>/manifests/<depotId>_<manifestId>.manifest`, `apps/<appId>/meta.json`,
//! and optional `apps/<appId>/builds/<branch>-<buildId>.json`.

use std::collections::{HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Map, Value};

use crate::bundle::{
    format_depot_keys, merge_keys, parse_depot_keys, parse_key_vdf, parse_lua_keys,
    parse_lua_tokens, Bundle, ManifestBlob,
};
use crate::steaminfo::AppInfo;

/// Local manifest/key archive backed by a directory on disk.
#[derive(Debug, Clone, Default)]
pub struct Archive {
    pub local_dir: Option<PathBuf>,
}

impl Archive {
    pub fn new(local_dir: Option<PathBuf>) -> Self {
        Self { local_dir }
    }

    /// Reads keys and manifests for `app_id` from the archive, returning `None`
    /// when no manifest or no depot key could be recovered.
    pub fn load_local(
        &self,
        app_id: u32,
        preferred_manifests: &HashMap<u32, String>,
    ) -> Option<Bundle> {
        let local_dir = match self.local_dir.as_deref() {
            Some(dir) if !dir.as_os_str().to_string_lossy().trim().is_empty() => dir,
            _ => return None,
        };
        let app_dir = local_dir.join("apps").join(app_id.to_string());
        let keys_dir = app_dir.join("keys");
        let manifests_dir = app_dir.join("manifests");

        let mut keys: HashMap<u32, [u8; 32]> = HashMap::new();
        let mut app_tokens: HashMap<u32, String> = HashMap::new();
        let mut has_depot_keys = false;

        // Parse `.lua` and `key.vdf` first; the canonical `depot.keys` wins last.
        for (name, entry) in list_dir_sorted(&keys_dir) {
            let lower = name.to_lowercase();
            if lower == "depot.keys" {
                has_depot_keys = true;
            } else if lower.ends_with(".lua") {
                if let Ok(raw) = fs::read(entry.path()) {
                    let text = String::from_utf8_lossy(&raw);
                    if let Ok(parsed) = parse_lua_keys(&text) {
                        merge_keys(&mut keys, &parsed);
                    }
                    for (id, token) in parse_lua_tokens(&text) {
                        app_tokens.insert(id, token);
                    }
                }
            } else if lower == "key.vdf" {
                if let Ok(raw) = fs::read(entry.path()) {
                    if let Ok(parsed) = parse_key_vdf(&String::from_utf8_lossy(&raw)) {
                        merge_keys(&mut keys, &parsed);
                    }
                }
            }
        }
        if has_depot_keys {
            if let Ok(raw) = fs::read(keys_dir.join("depot.keys")) {
                let parsed = parse_depot_keys(&String::from_utf8_lossy(&raw));
                merge_keys(&mut keys, &parsed);
            }
        }

        // Choose one manifest per depot: the preferred id wins, otherwise the
        // lexicographically greatest id, ties broken by a newer mod time.
        let mut chosen: HashMap<u32, Candidate> = HashMap::new();
        for (name, entry) in list_dir_sorted(&manifests_dir) {
            let Some((depot_id, manifest_id)) = parse_manifest_file_name(&name) else {
                continue;
            };
            let preferred = preferred_manifests
                .get(&depot_id)
                .is_some_and(|want| !want.is_empty() && want == &manifest_id);
            let candidate = Candidate {
                manifest_id,
                file_name: name,
                path: entry.path(),
                mod_time: entry
                    .metadata()
                    .ok()
                    .and_then(|metadata| metadata.modified().ok())
                    .unwrap_or(UNIX_EPOCH),
                preferred,
            };
            let replace = match chosen.get(&depot_id) {
                None => true,
                Some(previous) => {
                    !previous.preferred
                        && (candidate.preferred
                            || candidate.manifest_id > previous.manifest_id
                            || (candidate.manifest_id == previous.manifest_id
                                && candidate.mod_time > previous.mod_time))
                }
            };
            if replace {
                chosen.insert(depot_id, candidate);
            }
        }

        let mut candidates: Vec<(u32, Candidate)> = chosen.into_iter().collect();
        candidates.sort_by_key(|candidate| candidate.0);
        let mut manifests = Vec::new();
        for (depot_id, candidate) in candidates {
            // Unreadable files read as empty, matching Go's skip-on-error behavior.
            let data = fs::read(&candidate.path).unwrap_or_default();
            if data.is_empty() {
                continue;
            }
            manifests.push(ManifestBlob {
                depot_id,
                manifest_id: candidate.manifest_id,
                file_name: candidate.file_name,
                data,
            });
        }

        if manifests.is_empty() || keys.is_empty() {
            return None;
        }
        Some(Bundle {
            keys,
            app_tokens,
            manifests,
            source_name: "local-archive".to_string(),
        })
    }

    /// Persists bundle keys, immutable manifest files, metadata, an optional build
    /// record, and `index.json` under `local_dir`.
    pub fn save_local(
        &self,
        app_id: u32,
        title: &str,
        branch: &str,
        build_id: &str,
        bundle: &Bundle,
    ) -> Result<(), String> {
        let local_dir = match self.local_dir.as_deref() {
            Some(dir) if !dir.as_os_str().to_string_lossy().trim().is_empty() => dir,
            _ => return Err("archive LocalDir is empty".to_string()),
        };
        let branch = normalize_branch(branch);
        let build_id = build_id.trim();
        let title = title.trim();
        let now = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
        let app_dir = local_dir.join("apps").join(app_id.to_string());
        let keys_dir = app_dir.join("keys");
        let manifests_dir = app_dir.join("manifests");

        fs::create_dir_all(&keys_dir).map_err(|err| format!("creating keys directory: {err}"))?;
        fs::create_dir_all(&manifests_dir)
            .map_err(|err| format!("creating manifests directory: {err}"))?;

        // Merge and rewrite keys/depot.keys.
        let keys_path = keys_dir.join("depot.keys");
        let mut merged_keys: HashMap<u32, [u8; 32]> = HashMap::new();
        if let Ok(raw) = fs::read(&keys_path) {
            let existing = parse_depot_keys(&String::from_utf8_lossy(&raw));
            merge_keys(&mut merged_keys, &existing);
        }
        merge_keys(&mut merged_keys, &bundle.keys);
        fs::write(&keys_path, format_depot_keys(&merged_keys))
            .map_err(|err| format!("writing depot.keys: {err}"))?;

        // Write immutable manifest files; existing files are never overwritten.
        for manifest in &bundle.manifests {
            if manifest.manifest_id.is_empty() || manifest.data.is_empty() {
                continue;
            }
            let file_name = format!("{}_{}.manifest", manifest.depot_id, manifest.manifest_id);
            let mut file = match OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(manifests_dir.join(&file_name))
            {
                Ok(file) => file,
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(err) => return Err(format!("writing manifest {file_name}: {err}")),
            };
            file.write_all(&manifest.data)
                .map_err(|err| format!("writing manifest {file_name}: {err}"))?;
        }

        // Update meta.json on top of the existing object so unknown fields
        // (s3Bucket/s3Keys, a prior title/buildId) survive the save.
        let meta_path = app_dir.join("meta.json");
        let existing_meta = read_json_object(&meta_path);
        let meta_title = if title.is_empty() {
            json_string(existing_meta.as_ref(), "title")
        } else {
            title.to_string()
        };
        let meta_build = if build_id.is_empty() {
            json_string(existing_meta.as_ref(), "buildId")
        } else {
            build_id.to_string()
        };
        let mut depots = Map::new();
        if let Some(existing) = existing_meta.as_ref() {
            for (key, value) in extract_meta_depots(existing) {
                depots.insert(key, value);
            }
        }
        for (key, value) in bundle_depots(bundle) {
            depots.insert(key, value);
        }
        let mut meta = existing_meta
            .as_ref()
            .and_then(|value| value.as_object().cloned())
            .unwrap_or_default();
        meta.insert("appId".to_string(), json!(app_id));
        insert_if_not_empty(&mut meta, "title", &meta_title);
        meta.insert("branch".to_string(), Value::String(branch.clone()));
        insert_if_not_empty(&mut meta, "buildId", &meta_build);
        meta.insert("updatedAt".to_string(), Value::String(now.clone()));
        meta.insert("depots".to_string(), Value::Object(depots));
        write_json_file(&meta_path, &Value::Object(meta))
            .map_err(|err| format!("writing meta.json: {err}"))?;

        // Optional builds/<branch>-<buildId>.json record.
        if !build_id.is_empty() {
            let builds_dir = app_dir.join("builds");
            fs::create_dir_all(&builds_dir)
                .map_err(|err| format!("creating builds directory: {err}"))?;
            let mut record = Map::new();
            record.insert("appId".to_string(), json!(app_id));
            insert_if_not_empty(&mut record, "title", &meta_title);
            record.insert("branch".to_string(), Value::String(branch.clone()));
            record.insert("buildId".to_string(), Value::String(build_id.to_string()));
            record.insert("savedAt".to_string(), Value::String(now.clone()));
            record.insert(
                "manifests".to_string(),
                Value::Object(bundle_depots(bundle)),
            );
            let file_name = format!(
                "{}-{}.json",
                sanitize_file_component(&branch),
                sanitize_file_component(build_id)
            );
            write_json_file(&builds_dir.join(file_name), &Value::Object(record))
                .map_err(|err| format!("writing build record: {err}"))?;
        }

        // Update index.json, preserving other apps and existing branches.
        let index_path = local_dir.join("index.json");
        let index_value = read_json_object(&index_path);
        let mut apps = index_value
            .as_ref()
            .and_then(|index| index.get("apps"))
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        let app_key = app_id.to_string();
        let mut entry = match apps.remove(&app_key) {
            Some(Value::Object(object)) => object,
            _ => Map::new(),
        };
        let mut branches = Vec::new();
        if let Some(Value::Array(existing)) = entry.get("branches") {
            for branch in existing {
                if let Some(text) = branch.as_str() {
                    branches.push(text.to_string());
                }
            }
        }
        entry.insert("appId".to_string(), json!(app_id));
        insert_if_not_empty(&mut entry, "title", &meta_title);
        entry.insert(
            "branches".to_string(),
            json!(append_unique_sorted(&branches, &branch)),
        );
        entry.insert("updatedAt".to_string(), Value::String(now.clone()));
        apps.insert(app_key, Value::Object(entry));
        let index = json!({ "updatedAt": now, "apps": apps });
        write_json_file(&index_path, &index).map_err(|err| format!("writing index.json: {err}"))?;
        Ok(())
    }
}

/// Reports whether bundle keys and manifests match the latest manifest ids in
/// `app_info` for `branch`. Empty bundles or missing app info are never fresh.
pub fn is_fresh(bundle: &Bundle, app_info: Option<&AppInfo>, branch: &str) -> bool {
    if bundle.manifests.is_empty() || bundle.keys.is_empty() {
        return false;
    }
    let Some(app_info) = app_info else {
        return false;
    };
    let branch = normalize_branch(branch);
    let mut manifest_by_depot: HashMap<u32, String> = HashMap::new();
    for manifest in &bundle.manifests {
        manifest_by_depot.insert(manifest.depot_id, manifest.manifest_id.clone());
        if let Some(meta) = app_info.depots.get(&manifest.depot_id) {
            let live = meta
                .latest_manifests
                .get(&branch)
                .map_or("", String::as_str);
            if !live.is_empty() && live != manifest.manifest_id {
                return false;
            }
        }
    }
    for (depot_id, meta) in &app_info.depots {
        let live = meta
            .latest_manifests
            .get(&branch)
            .map_or("", String::as_str);
        if live.is_empty() {
            continue;
        }
        if bundle.keys.contains_key(depot_id) && !manifest_by_depot.contains_key(depot_id) {
            return false;
        }
    }
    true
}

/// One manifest file considered while choosing the load candidate per depot.
struct Candidate {
    manifest_id: String,
    file_name: String,
    path: PathBuf,
    mod_time: SystemTime,
    preferred: bool,
}

fn list_dir_sorted(dir: &Path) -> Vec<(String, fs::DirEntry)> {
    let mut out = Vec::new();
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            if let Ok(kind) = entry.file_type() {
                if kind.is_dir() {
                    continue;
                }
            }
            out.push((entry.file_name().to_string_lossy().into_owned(), entry));
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// Parses `<depotId>_<manifestId>.manifest` names case-insensitively, mirroring
/// Go's `^(\d+)_(\d+)\.manifest$` regex.
fn parse_manifest_file_name(name: &str) -> Option<(u32, String)> {
    let lower = name.to_lowercase();
    let stem = lower.strip_suffix(".manifest")?;
    let (depot, manifest) = stem.split_once('_')?;
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    if !digits(depot) || !digits(manifest) {
        return None;
    }
    Some((depot.parse().ok()?, manifest.to_string()))
}

fn read_json_object(path: &Path) -> Option<Value> {
    let raw = fs::read(path).ok()?;
    let value = serde_json::from_slice::<Value>(&raw).ok()?;
    value.is_object().then_some(value)
}

fn write_json_file(path: &Path, value: &Value) -> Result<(), String> {
    let mut text = serde_json::to_string_pretty(value).map_err(|err| err.to_string())?;
    text.push('\n');
    fs::write(path, text).map_err(|err| err.to_string())
}

fn json_string(meta: Option<&Value>, key: &str) -> String {
    match meta.and_then(|value| value.get(key)) {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => number.to_string(),
        _ => String::new(),
    }
}

fn insert_if_not_empty(map: &mut Map<String, Value>, key: &str, value: &str) {
    if !value.is_empty() {
        map.insert(key.to_string(), Value::String(value.to_string()));
    }
}

/// Extracts meta.json `depots`, tolerating string, number, and
/// `{manifestId|manifest_id|gid}` object values.
fn extract_meta_depots(meta: &Value) -> Map<String, Value> {
    let mut out = Map::new();
    let depots = match meta.get("depots") {
        Some(Value::Object(depots)) => depots,
        _ => return out,
    };
    for (key, value) in depots {
        if key.is_empty() {
            continue;
        }
        let manifest_id = depot_ref_to_string(value);
        if !manifest_id.is_empty() {
            out.insert(key.clone(), Value::String(manifest_id));
        }
    }
    out
}

fn depot_ref_to_string(value: &Value) -> String {
    match value {
        Value::String(text) => text.trim().to_string(),
        Value::Number(number) => number.to_string(),
        Value::Object(object) => {
            for key in ["manifestId", "manifest_id", "gid"] {
                let candidate = match object.get(key) {
                    Some(Value::String(text)) => text.trim().to_string(),
                    Some(Value::Number(number)) => number.to_string(),
                    _ => String::new(),
                };
                if !candidate.is_empty() {
                    return candidate;
                }
            }
            String::new()
        }
        _ => String::new(),
    }
}

/// Maps the bundle's non-empty manifest entries to depot id -> manifest id.
fn bundle_depots(bundle: &Bundle) -> Map<String, Value> {
    let mut depots = Map::new();
    for manifest in &bundle.manifests {
        if !manifest.manifest_id.is_empty() {
            depots.insert(
                manifest.depot_id.to_string(),
                Value::String(manifest.manifest_id.clone()),
            );
        }
    }
    depots
}

fn append_unique_sorted(items: &[String], item: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for existing in items {
        let trimmed = existing.trim();
        if !trimmed.is_empty() && seen.insert(trimmed.to_string()) {
            out.push(trimmed.to_string());
        }
    }
    if !item.is_empty() && seen.insert(item.to_string()) {
        out.push(item.to_string());
    }
    out.sort();
    out
}

fn normalize_branch(branch: &str) -> String {
    let trimmed = branch.trim();
    if trimmed.is_empty() {
        "public".to_string()
    } else {
        trimmed.to_string()
    }
}

fn sanitize_file_component(value: &str) -> String {
    value
        .trim()
        .replace(['/', '\\'], "_")
        .replace("..", "_")
        .replace(':', "_")
}

#[cfg(test)]
#[path = "archive_tests.rs"]
mod tests;
