//! Fetching manifest bundles from user-configured endpoint templates, the optional
//! SteamTools key fallback, and the HubcapManifest last-resort mirror.

use std::collections::{BTreeMap, HashMap};
use std::time::Duration;

use serde_json::Value;

use crate::bundle::{
    hex_key, merge_keys, parse_key_vdf, parse_lua_keys, parse_lua_tokens, parse_zip_bundle, Bundle,
};
use crate::steaminfo::BROWSER_USER_AGENT;
use crate::wire::Wire;

const STEAMTOOLS_GENERATE_URL: &str = "https://steamtools.games/api/generate";
const HUBBAP_TEMPLATE: &str = "https://hubcapmanifest.com/api/v1/manifest/{appId}";

/// The default client for mirror/archive requests: 45 s per request, browser-like.
pub fn http_client() -> std::result::Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(45))
        .build()
        .map_err(|err| format!("could not create HTTP client: {err}"))
}

/// Hubcap's endpoint template (the caller adds the `Authorization: Bearer <key>` header).
pub fn hubcap_template() -> &'static str {
    HUBBAP_TEMPLATE
}

fn fill_template(template: &str, app_id: u32) -> String {
    let app = app_id.to_string();
    template
        .trim()
        .replace("{appId}", &app)
        .replace("{appid}", &app)
}

async fn get_bytes(
    client: &reqwest::Client,
    url: &str,
    headers: &BTreeMap<String, String>,
) -> std::result::Result<(u16, Vec<u8>), String> {
    let mut request = client.get(url).header("User-Agent", BROWSER_USER_AGENT);
    for (name, value) in headers {
        request = request.header(name.as_str(), value.as_str());
    }
    let response = request
        .send()
        .await
        .map_err(|err| format!("request failed: {err}"))?;
    let status = response.status().as_u16();
    let body = response
        .bytes()
        .await
        .map_err(|err| format!("read failed: {err}"))?;
    Ok((status, body.to_vec()))
}

/// Tries each template in order; the first ZIP bundle holding at least one manifest wins.
/// Errors list every failed source so the player knows which endpoint to fix.
pub async fn fetch_manifest_bundle(
    client: &reqwest::Client,
    templates: &[String],
    headers: &BTreeMap<String, String>,
    app_id: u32,
    log: &Wire,
) -> std::result::Result<Bundle, String> {
    if templates.iter().all(|template| template.trim().is_empty()) {
        return Err(format!(
            "no manifest URL templates configured for AppID {app_id}"
        ));
    }
    let mut errors = Vec::new();
    let total = templates.len();
    for (index, template) in templates.iter().enumerate() {
        if template.trim().is_empty() {
            continue;
        }
        let url = fill_template(template, app_id);
        log.log(format!(
            "Trying manifest source {}/{total}: {url}",
            index + 1
        ));
        let (status, body) = match get_bytes(client, &url, headers).await {
            Ok(answer) => answer,
            Err(reason) => {
                let text = format!("source {}: {reason}", index + 1);
                log.log(&text);
                errors.push(text);
                continue;
            }
        };
        if status != 200 {
            let text = format!("source {}: HTTP {status}", index + 1);
            log.log(&text);
            errors.push(text);
            continue;
        }
        match parse_zip_bundle(&body, &url) {
            Ok(bundle) if !bundle.manifests.is_empty() => return Ok(bundle),
            Ok(_) => {
                let text = format!(
                    "source {}: zip archive contained 0 manifest files",
                    index + 1
                );
                log.log(&text);
                errors.push(text);
            }
            Err(reason) => {
                let text = format!("source {}: {reason}", index + 1);
                log.log(&text);
                errors.push(text);
            }
        }
    }
    Err(format!(
        "all manifest sources failed for AppID {app_id} ({})",
        errors.join("; ")
    ))
}

fn resolve_url(base: &str, target: &str) -> String {
    let target = target.trim();
    if target.is_empty() {
        return String::new();
    }
    reqwest::Url::parse(base)
        .and_then(|base| base.join(target))
        .map(|url| url.to_string())
        .unwrap_or_else(|_| target.to_owned())
}

/// Fetches depot decryption keys and app tokens from SteamTools (opt-in fallback for bundles
/// that lack keys). Never logs tokens or keys.
pub async fn fetch_steamtools_keys(
    client: &reqwest::Client,
    app_id: u32,
    branch: &str,
    log: &Wire,
) -> std::result::Result<(HashMap<u32, [u8; 32]>, HashMap<u32, String>), String> {
    let branch = if branch.trim().is_empty() {
        "public"
    } else {
        branch.trim()
    };
    let payload = serde_json::json!({ "appId": app_id.to_string(), "branch": branch });
    let response = client
        .post(STEAMTOOLS_GENERATE_URL)
        .header("User-Agent", BROWSER_USER_AGENT)
        .header("Content-Type", "application/json")
        .json(&payload)
        .send()
        .await
        .map_err(|err| format!("steamtools generate request failed: {err}"))?;
    let status = response.status().as_u16();
    if status == 429 {
        let retry = response
            .headers()
            .get("retry-after")
            .and_then(|value| value.to_str().ok())
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(|value| format!(" (Retry-After: {value})"))
            .unwrap_or_default();
        return Err(format!(
            "steamtools rate limited (HTTP 429{retry}) for AppID {app_id}"
        ));
    }
    if status != 200 {
        return Err(format!("steamtools returned HTTP {status}"));
    }
    let body = response
        .bytes()
        .await
        .map_err(|err| format!("steamtools read response failed: {err}"))?;
    let parsed: Value = serde_json::from_slice(&body)
        .map_err(|err| format!("invalid steamtools JSON response: {err}"))?;
    let code = parsed.get("code").and_then(Value::as_i64).unwrap_or(0);
    if code != 0 {
        let message = ["message", "msg"]
            .iter()
            .find_map(|key| parsed.get(*key).and_then(Value::as_str))
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .unwrap_or("unknown error");
        return Err(format!("steamtools API error (code {code}): {message}"));
    }
    let data = parsed.get("data").cloned().unwrap_or(Value::Null);
    let field = |name: &str| {
        data.get(name)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    };
    let download_url = field("downloadUrl");
    let lua_url = field("luaUrl");
    let key_vdf_url = field("keyVdfUrl");

    let mut keys: HashMap<u32, [u8; 32]> = HashMap::new();
    let mut tokens: HashMap<u32, String> = HashMap::new();
    let mut errors = Vec::new();

    if let Some(url) = download_url {
        let resolved = resolve_url(STEAMTOOLS_GENERATE_URL, &url);
        match get_bytes(client, &resolved, &BTreeMap::new()).await {
            Ok((200, bytes)) => match parse_zip_bundle(&bytes, &resolved) {
                Ok(bundle) => {
                    merge_keys(&mut keys, &bundle.keys);
                    tokens.extend(bundle.app_tokens);
                    if !keys.is_empty() || (lua_url.is_none() && key_vdf_url.is_none()) {
                        return Ok((keys, tokens));
                    }
                }
                Err(reason) => {
                    let text = format!("downloadUrl parse failed: {reason}");
                    log.log(&text);
                    errors.push(text);
                }
            },
            Ok((status, _)) => {
                let text = format!("downloadUrl returned HTTP {status}");
                log.log(&text);
                errors.push(text);
            }
            Err(reason) => {
                let text = format!("downloadUrl fetch failed: {reason}");
                log.log(&text);
                errors.push(text);
            }
        }
    }

    let mut any_fallback = false;
    if let Some(url) = lua_url {
        let resolved = resolve_url(STEAMTOOLS_GENERATE_URL, &url);
        match get_bytes(client, &resolved, &BTreeMap::new()).await {
            Ok((200, bytes)) => {
                let text = String::from_utf8_lossy(&bytes);
                match parse_lua_keys(&text) {
                    Ok(parsed) => {
                        merge_keys(&mut keys, &parsed);
                        tokens.extend(parse_lua_tokens(&text));
                        any_fallback = true;
                    }
                    Err(reason) => {
                        let line = format!("luaUrl parse failed: {reason}");
                        log.log(&line);
                        errors.push(line);
                    }
                }
            }
            Ok((status, _)) => {
                let line = format!("luaUrl returned HTTP {status}");
                log.log(&line);
                errors.push(line);
            }
            Err(reason) => {
                let line = format!("luaUrl fetch failed: {reason}");
                log.log(&line);
                errors.push(line);
            }
        }
    }
    if let Some(url) = key_vdf_url {
        let resolved = resolve_url(STEAMTOOLS_GENERATE_URL, &url);
        match get_bytes(client, &resolved, &BTreeMap::new()).await {
            Ok((200, bytes)) => match parse_key_vdf(&String::from_utf8_lossy(&bytes)) {
                Ok(parsed) => {
                    merge_keys(&mut keys, &parsed);
                    any_fallback = true;
                }
                Err(reason) => {
                    let line = format!("keyVdfUrl parse failed: {reason}");
                    log.log(&line);
                    errors.push(line);
                }
            },
            Ok((status, _)) => {
                let line = format!("keyVdfUrl returned HTTP {status}");
                log.log(&line);
                errors.push(line);
            }
            Err(reason) => {
                let line = format!("keyVdfUrl fetch failed: {reason}");
                log.log(&line);
                errors.push(line);
            }
        }
    }

    if any_fallback {
        return Ok((keys, tokens));
    }
    if !errors.is_empty() {
        return Err(format!(
            "steamtools key download failed for AppID {app_id} ({})",
            errors.join("; ")
        ));
    }
    Err(format!(
        "steamtools response contained no key URLs for AppID {app_id}"
    ))
}

/// Lowercase hex form of a key, for logging-free diagnostics and archive keys.
pub fn key_hex(key: &[u8; 32]) -> String {
    hex_key(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn templates_replace_both_spellings() {
        assert_eq!(
            fill_template(" https://x.example/{appId}/a?b={appid} ", 440),
            "https://x.example/440/a?b=440"
        );
    }

    #[test]
    fn steamtools_relative_urls_resolve_against_the_api() {
        assert_eq!(
            resolve_url(STEAMTOOLS_GENERATE_URL, "/files/a.lua"),
            "https://steamtools.games/files/a.lua"
        );
        assert_eq!(
            resolve_url(STEAMTOOLS_GENERATE_URL, "https://cdn.example/x.zip"),
            "https://cdn.example/x.zip"
        );
        assert_eq!(resolve_url(STEAMTOOLS_GENERATE_URL, "  "), "");
    }

    #[test]
    fn hubcap_template_has_the_app_placeholder() {
        assert!(hubcap_template().contains("{appId}"));
        assert_eq!(
            fill_template(hubcap_template(), 70),
            "https://hubcapmanifest.com/api/v1/manifest/70"
        );
    }
}
