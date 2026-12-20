//! Port of the Go `internal/steaminfo` package: PICS appinfo parsing for api.steamcmd.net
//! plus the depot OS/arch/language/DLC filter rules used before downloading a depot.

use std::collections::HashMap;
use std::str::FromStr;

use serde_json::Value;

/// Browser-like User-Agent sent to `api.steamcmd.net`, which rejects default HTTP clients.
pub const BROWSER_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

/// Metadata for one depot advertised by PICS.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DepotMeta {
    pub depot_id: u32,
    pub os_list: Vec<String>,
    pub os_arch: String,
    pub language: String,
    pub dlc_app_id: u32,
    pub shared_install: bool,
    pub max_size: u64,
    /// Branch name -> latest manifest gid for that branch.
    pub latest_manifests: HashMap<String, String>,
}

/// One entry of `config.launch` (Go's `Type` field is exposed as `kind`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LaunchEntry {
    pub executable: String,
    pub arguments: String,
    pub working_dir: String,
    pub os_list: Vec<String>,
    pub os_arch: String,
    pub kind: String,
    pub description: String,
}

/// PICS metadata for one app on one branch.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AppInfo {
    pub app_id: u32,
    pub name: String,
    pub depots: HashMap<u32, DepotMeta>,
    pub launches: Vec<LaunchEntry>,
    pub build_id: String,
}

/// Fetches appinfo for `app_id` from api.steamcmd.net and parses it for `branch`.
pub async fn fetch(client: &reqwest::Client, app_id: u32, branch: &str) -> Result<AppInfo, String> {
    let url = format!("https://api.steamcmd.net/v1/info/{app_id}");
    let response = client
        .get(url)
        .header("User-Agent", BROWSER_USER_AGENT)
        .send()
        .await
        .map_err(|e| format!("steamcmd appinfo request failed: {e}"))?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!(
            "steamcmd appinfo returned HTTP {}",
            status.as_u16()
        ));
    }
    let body = response
        .bytes()
        .await
        .map_err(|e| format!("steamcmd appinfo read failed: {e}"))?;
    parse(&body, app_id, branch)
}

/// Parses raw api.steamcmd.net JSON appinfo for `app_id`, honoring `branch` (blank => "public").
pub fn parse(raw: &[u8], app_id: u32, branch: &str) -> Result<AppInfo, String> {
    let branch = branch.trim();
    let branch = if branch.is_empty() { "public" } else { branch };

    let root: Value =
        serde_json::from_slice(raw).map_err(|e| format!("invalid steamcmd appinfo JSON: {e}"))?;
    match root.get("status") {
        None | Some(Value::Null) => {}
        Some(Value::String(s)) if s.is_empty() || s.eq_ignore_ascii_case("success") => {}
        Some(Value::String(s)) => {
            return Err(format!("steamcmd appinfo status {s:?} for AppID {app_id}"));
        }
        Some(_) => return Err("invalid steamcmd appinfo JSON: status is not a string".to_owned()),
    }
    let data = match root.get("data") {
        None | Some(Value::Null) => return Err(format!("appinfo missing data for AppID {app_id}")),
        Some(v) if v.is_object() => v,
        Some(_) => return Err("invalid steamcmd appinfo JSON: data is not an object".to_owned()),
    };
    let node = match data.get(app_id.to_string()) {
        None | Some(Value::Null) => return Err(format!("appinfo missing data for AppID {app_id}")),
        Some(v) if v.is_object() => v,
        Some(_) => return Err(format!("failed parsing appinfo node for AppID {app_id}")),
    };

    let mut info = AppInfo {
        app_id,
        name: text_of(node.get("common").and_then(|c| c.get("name")))
            .trim()
            .to_owned(),
        ..AppInfo::default()
    };

    let depots = node.get("depots").and_then(Value::as_object);
    if let Some(branch_node) = depots
        .and_then(|d| d.get("branches"))
        .and_then(Value::as_object)
        .and_then(|b| b.get(branch))
    {
        info.build_id = text_of(branch_node.get("buildid")).trim().to_owned();
    }
    if let Some(map) = depots {
        let mut parsed = HashMap::with_capacity(map.len());
        for (key, value) in map {
            let Some(depot_id) = parse_depot_key(key) else {
                continue;
            };
            if let Some(meta) = parse_depot(value, depot_id) {
                parsed.insert(depot_id, meta);
            }
        }
        info.depots = parsed;
    }

    if let Some(launch) = node
        .get("config")
        .and_then(|c| c.get("launch"))
        .and_then(Value::as_object)
    {
        let mut keys: Vec<&str> = launch.keys().map(String::as_str).collect();
        keys.sort_by(|a, b| match (a.parse::<i64>(), b.parse::<i64>()) {
            (Ok(na), Ok(nb)) => na.cmp(&nb),
            _ => a.cmp(b),
        });
        for key in keys {
            let Some(entry) = launch.get(key) else {
                continue;
            };
            let config = entry.get("config");
            info.launches.push(LaunchEntry {
                executable: text_of(entry.get("executable")),
                arguments: text_of(entry.get("arguments")),
                working_dir: text_of(entry.get("workingdir")),
                os_list: split_csv(&text_of(config.and_then(|c| c.get("oslist")))),
                os_arch: text_of(config.and_then(|c| c.get("osarch")))
                    .trim()
                    .to_owned(),
                kind: text_of(entry.get("type")),
                description: text_of(entry.get("description")),
            });
        }
    }

    Ok(info)
}

/// Reports whether a depot should be downloaded for the requested OS/arch/language/DLC filters.
pub fn should_download_depot(
    meta: Option<&DepotMeta>,
    target_os: &str,
    target_arch: &str,
    target_lang: &str,
    all_langs: bool,
    include_dlc: bool,
) -> bool {
    let Some(meta) = meta else {
        return true;
    };
    if meta.shared_install {
        return false;
    }
    if meta.dlc_app_id != 0 && !include_dlc {
        return false;
    }

    let target_os = target_os.trim();
    if !target_os.is_empty()
        && !target_os.eq_ignore_ascii_case("all")
        && !meta.os_list.is_empty()
        && !meta
            .os_list
            .iter()
            .any(|os| os.eq_ignore_ascii_case(target_os))
    {
        return false;
    }

    let target_arch = target_arch.trim();
    if !target_arch.is_empty()
        && !target_arch.eq_ignore_ascii_case("all")
        && !meta.os_arch.is_empty()
        && !meta.os_arch.eq_ignore_ascii_case(target_arch)
    {
        return false;
    }

    if !all_langs && !meta.language.is_empty() {
        let trimmed = target_lang.trim();
        let lang = if trimmed.is_empty() {
            "english"
        } else {
            trimmed
        };
        if !meta.language.eq_ignore_ascii_case(lang) {
            return false;
        }
    }

    true
}

/// Parses one depot node; `None` mirrors Go skipping depots with malformed numeric fields.
fn parse_depot(value: &Value, depot_id: u32) -> Option<DepotMeta> {
    let config = value.get("config");
    let dlc_app_id = flex_uint::<u32>(value.get("dlcappid"))?;
    let max_size = flex_uint::<u64>(value.get("maxsize"))?;

    let mut latest_manifests = HashMap::new();
    if let Some(map) = value.get("manifests").and_then(Value::as_object) {
        for (name, gid) in map {
            let name = name.trim();
            let gid = manifest_gid(gid).trim().to_owned();
            if !name.is_empty() && !gid.is_empty() {
                latest_manifests.insert(name.to_owned(), gid);
            }
        }
    }

    Some(DepotMeta {
        depot_id,
        os_list: split_csv(&text_of(config.and_then(|c| c.get("oslist")))),
        os_arch: text_of(config.and_then(|c| c.get("osarch")))
            .trim()
            .to_owned(),
        language: text_of(config.and_then(|c| c.get("language")))
            .trim()
            .to_owned(),
        dlc_app_id,
        shared_install: flex_bool(value.get("sharedinstall")),
        max_size,
        latest_manifests,
    })
}

/// Go `strconv.ParseUint(key, 10, 32)`: ASCII digits only, must fit in u32.
fn parse_depot_key(key: &str) -> Option<u32> {
    if key.is_empty() || !key.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    key.parse::<u32>().ok()
}

/// Splits a comma-separated list, trimming entries and dropping empties.
fn split_csv(raw: &str) -> Vec<String> {
    if raw.trim().is_empty() {
        return Vec::new();
    }
    raw.split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Go `flexString`: strings pass through, numbers/booleans degrade to their text form.
fn text_of(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
    }
}

/// Go `flexUint32`/`flexUint64`: text form parsed as integer; empty/absent is zero.
fn flex_uint<T>(value: Option<&Value>) -> Option<T>
where
    T: FromStr + Default,
{
    let text = text_of(value);
    let text = text.trim();
    if text.is_empty() {
        return Some(T::default());
    }
    text.parse::<T>().ok()
}

/// Go `flexBool`: real booleans, or "1"/"true" (case-insensitive) text.
fn flex_bool(value: Option<&Value>) -> bool {
    match value {
        Some(Value::Bool(b)) => *b,
        _ => {
            let text = text_of(value);
            text == "1" || text.eq_ignore_ascii_case("true")
        }
    }
}

/// Go `rawManifestRef`: a bare string/number gid or an object carrying `gid`.
fn manifest_gid(value: &Value) -> String {
    match value {
        Value::Object(map) => text_of(map.get("gid")),
        Value::Null => String::new(),
        other => text_of(Some(other)),
    }
}

#[cfg(test)]
#[path = "steaminfo_tests.rs"]
mod tests;
