//! The public surface of one extension, read from its code and manifests: `config` keys come
//! from a manifest's `configSchema`, or from `config.schema.json` if an extension has one;
//! `game-setting` keys from a manifest's `gameSettingsSchema`, or from
//! `game-settings.schema.json`; `service-event` names from a manifest's `service.events`.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::scan::{
    code_of, const_names, is_daemon_rpc, is_error_code, is_ident, literal_at, string_literals,
};

/// One documentable thing the code exposes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Surface {
    pub extension: String,
    pub category: &'static str,
    pub token: String,
    /// Repo-relative, with `/` separators.
    pub source: String,
}

/// The names in `const METHODS: &[&str] = &[...];` (optionally `pub` or `pub(crate)`).
pub fn methods(wire: &str) -> Result<Vec<String>, String> {
    match const_names(wire, "METHODS") {
        None => Err("no `const METHODS` found".to_owned()),
        Some(names) if names.is_empty() => Err("the METHODS const lists no method".to_owned()),
        Some(names) => Ok(names),
    }
}

/// The names in `const NOTIFICATIONS_IN: &[&str] = &[...];`, the notifications a long-lived
/// sidecar takes from the host; none when the const is absent.
pub fn notifications_in(wire: &str) -> Vec<String> {
    const_names(wire, "NOTIFICATIONS_IN").unwrap_or_default()
}

/// `X` of every `notify("X"`.
pub fn notifications_out(wire: &str) -> Vec<String> {
    let code = code_of(wire);
    let mut found = Vec::new();
    for (at, _) in code.match_indices("notify(\"") {
        let quote = at + "notify(".len();
        if let Some((text, _)) = literal_at(&code, quote) {
            found.push(text);
        }
    }
    found
}

/// The values of `const NAME: i64 = <integer>;` that are JSON-RPC error codes
/// (-32768 to -32000); other `i64` consts are limits, not codes.
pub fn rpc_codes(source: &str) -> Vec<String> {
    let mut found = Vec::new();
    for line in code_of(source).lines() {
        let trimmed = line.trim();
        let bare = trimmed
            .strip_prefix("pub(crate) ")
            .or_else(|| trimmed.strip_prefix("pub "))
            .unwrap_or(trimmed);
        let Some(rest) = bare.strip_prefix("const ") else {
            continue;
        };
        let Some((name, value)) = rest.split_once(": i64 = ") else {
            continue;
        };
        if name.is_empty() || !name.bytes().all(is_ident) {
            continue;
        }
        let Some(value) = value.strip_suffix(';') else {
            continue;
        };
        if value
            .parse::<i64>()
            .is_ok_and(|n| (-32768..=-32000).contains(&n))
        {
            found.push(value.to_owned());
        }
    }
    found
}

/// `X` of every `var("X")` or `var_os("X")`.
pub fn env_vars(source: &str) -> Vec<String> {
    let code = code_of(source);
    let mut found = Vec::new();
    for call in ["var(\"", "var_os(\""] {
        for (at, _) in code.match_indices(call) {
            if at > 0 && is_ident(code.as_bytes()[at - 1]) {
                continue;
            }
            if let Some((text, _)) = literal_at(&code, at + call.len() - 1) {
                found.push(text);
            }
        }
    }
    found
}

/// The keys of the top-level `properties` of a config schema.
pub fn config_keys(schema: &str) -> Result<Vec<String>, String> {
    let value: Value = serde_json::from_str(schema).map_err(|e| e.to_string())?;
    Ok(property_keys(&value))
}

fn property_keys(schema: &Value) -> Vec<String> {
    schema
        .get("properties")
        .and_then(Value::as_object)
        .map(|p| p.keys().cloned().collect())
        .unwrap_or_default()
}

/// `(category, token)` pairs of one `lapis-extension.*.json` template, `config` keys from
/// the top-level `properties` of its `configSchema`, `game-setting` keys from those of its
/// `gameSettingsSchema`, `instance-config` keys from those of its `remote.instanceSchema` and
/// `service-event` names from its `service.events` included.
pub fn manifest(json: &str) -> Result<Vec<(&'static str, String)>, String> {
    let value: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let mut found = Vec::new();
    if let Some(kind) = value.get("kind").and_then(Value::as_str) {
        found.push(("kind", kind.to_owned()));
    }
    let lists = [
        ("provides", "capability"),
        ("permissions", "permission"),
        ("entryPoints", "entry-point"),
    ];
    for (key, category) in lists {
        let items = value.get(key).and_then(Value::as_array);
        for item in items.into_iter().flatten().filter_map(Value::as_str) {
            let token = item.strip_suffix(".exe").unwrap_or(item);
            found.push((category, token.to_owned()));
        }
    }
    if let Some(schema) = value.get("configSchema") {
        found.extend(property_keys(schema).into_iter().map(|k| ("config", k)));
    }
    if let Some(schema) = value.get("gameSettingsSchema") {
        found.extend(
            property_keys(schema)
                .into_iter()
                .map(|k| ("game-setting", k)),
        );
    }
    if let Some(schema) = value.get("remote").and_then(|r| r.get("instanceSchema")) {
        found.extend(
            property_keys(schema)
                .into_iter()
                .map(|k| ("instance-config", k)),
        );
    }
    let events = value.pointer("/service/events").and_then(Value::as_array);
    for name in events.into_iter().flatten().filter_map(Value::as_str) {
        found.push(("service-event", name.to_owned()));
    }
    Ok(found)
}

fn read(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn sorted_entries(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let entries = fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut paths = Vec::new();
    for entry in entries {
        paths.push(entry.map_err(|e| format!("{}: {e}", dir.display()))?.path());
    }
    paths.sort();
    Ok(paths)
}

/// Non-test `.rs` files under `dir`, sorted, recursively.
fn rust_files(dir: &Path, into: &mut Vec<PathBuf>) -> Result<(), String> {
    for path in sorted_entries(dir)? {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if path.is_dir() {
            rust_files(&path, into)?;
        } else if name.ends_with(".rs") && !name.ends_with("tests.rs") {
            into.push(path);
        }
    }
    Ok(())
}

/// Every surface of `extensions/<dir_name>` under `root`. A folder with neither
/// `src/wire.rs` nor a `lapis-extension.*.json` is a library crate: it has no method,
/// notification or wire rpc-code surfaces; everything else is still extracted. A folder
/// with a manifest but no `src/wire.rs` is an error.
pub fn extension(root: &Path, dir_name: &str) -> Result<Vec<Surface>, String> {
    let base = root.join("extensions").join(dir_name);
    let rel = |path: &Path| {
        let tail = path.strip_prefix(&base).unwrap_or(path);
        let tail = tail.to_string_lossy().replace('\\', "/");
        format!("extensions/{dir_name}/{tail}")
    };
    let mut surfaces: Vec<Surface> = Vec::new();
    let mut add = |category: &'static str, token: String, source: &str| {
        let seen = surfaces
            .iter()
            .any(|s| s.category == category && s.token == token);
        if !seen {
            surfaces.push(Surface {
                extension: dir_name.to_owned(),
                category,
                token,
                source: source.to_owned(),
            });
        }
    };

    let manifests: Vec<PathBuf> = sorted_entries(&base)?
        .into_iter()
        .filter(|path| {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            name.starts_with("lapis-extension.") && name.ends_with(".json")
        })
        .collect();
    let wire_path = base.join("src/wire.rs");
    let wire_rel = rel(&wire_path);
    // A library crate (no wire.rs and no manifest) has no wire surfaces.
    let library = !wire_path.is_file() && manifests.is_empty();
    let wire = if library {
        String::new()
    } else {
        read(&wire_path)?
    };
    if !library {
        let names = methods(&wire).map_err(|e| format!("{wire_rel}: {e}"))?;
        names.into_iter().for_each(|m| add("method", m, &wire_rel));
    }

    let main_path = base.join("src/main.rs");
    if main_path.is_file()
        && string_literals(&code_of(&read(&main_path)?)).contains(&"cancel".to_owned())
    {
        add("notification-in", "cancel".to_owned(), &rel(&main_path));
    }
    notifications_in(&wire)
        .into_iter()
        .for_each(|n| add("notification-in", n, &wire_rel));
    notifications_out(&wire)
        .into_iter()
        .for_each(|n| add("notification-out", n, &wire_rel));

    let error_path = base.join("src/error.rs");
    let error = if error_path.is_file() {
        read(&error_path)?
    } else {
        String::new()
    };
    rpc_codes(&wire)
        .into_iter()
        .for_each(|c| add("rpc-code", c, &wire_rel));
    let error_rel = rel(&error_path);
    rpc_codes(&error)
        .into_iter()
        .for_each(|c| add("rpc-code", c, &error_rel));
    for text in string_literals(&code_of(&error)) {
        if is_error_code(&text) {
            add("error-code", text, &error_rel);
        }
    }

    let mut files = Vec::new();
    rust_files(&base.join("src"), &mut files)?;
    for path in &files {
        let code = code_of(&read(path)?);
        let source = rel(path);
        // A nested `error.rs` (for example `src/group/error.rs`) also holds error codes.
        let nested_error = path.file_name().is_some_and(|n| n == "error.rs") && *path != error_path;
        for text in string_literals(&code) {
            if nested_error && is_error_code(&text) {
                add("error-code", text.clone(), &source);
            }
            if is_daemon_rpc(&text) {
                add("daemon-rpc", text, &source);
            }
        }
        env_vars(&code)
            .into_iter()
            .for_each(|v| add("env", v, &source));
    }

    for (file, category) in [
        ("config.schema.json", "config"),
        ("game-settings.schema.json", "game-setting"),
    ] {
        let schema_path = base.join(file);
        if schema_path.is_file() {
            let keys = config_keys(&read(&schema_path)?)
                .map_err(|e| format!("{}: {e}", rel(&schema_path)))?;
            keys.into_iter()
                .for_each(|k| add(category, k, &rel(&schema_path)));
        }
    }

    for path in &manifests {
        let found = manifest(&read(path)?).map_err(|e| format!("{}: {e}", rel(path)))?;
        found
            .into_iter()
            .for_each(|(category, token)| add(category, token, &rel(path)));
    }
    Ok(surfaces)
}

#[cfg(test)]
#[path = "extract_tests.rs"]
mod tests;
