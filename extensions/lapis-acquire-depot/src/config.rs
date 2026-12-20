//! The extension's effective configuration: defaults, the engine-written config file and
//! keychain secrets (`LAPIS_EXTENSION_SECRETS`). No manifest sources ship with Lapis; the
//! default list is empty and users add their own endpoints in the extension settings.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

pub const CONFIG_VARIABLE: &str = "LAPIS_EXTENSION_CONFIG";
pub const SECRETS_VARIABLE: &str = "LAPIS_EXTENSION_SECRETS";

const DEFAULT_BRANCH: &str = "public";
const DEFAULT_OS: &str = "windows";
const DEFAULT_ARCH: &str = "64";
const DEFAULT_LANGUAGE: &str = "english";
const DEFAULT_CONCURRENCY: u32 = 16;
const MAX_CONCURRENCY: u32 = 64;

/// Settings for manifest resolution and depot downloading.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Legacy single manifest endpoint (kept for old settings files).
    pub manifest_url_template: String,
    /// Ordered list of manifest endpoint templates; `{appId}` is replaced with the app id.
    /// Empty by default: Lapis ships no sources.
    pub manifest_url_templates: Vec<String>,
    /// Ask steamtools.games for missing keys (opt-in; off by default).
    pub use_steamtools_fallback: bool,
    pub branch: String,
    pub branch_password: String,
    pub os: String,
    pub osarch: String,
    pub language: String,
    pub all_languages: bool,
    pub include_dlc: bool,
    pub concurrency: u32,
    /// Optional Authorization header value for private manifest mirrors.
    pub custom_auth_header: String,
    /// Optional HubcapManifest API key (`smm_...`), a last-resort mirror fallback.
    pub hubcap_api_key: String,
    /// Optional custom CDN servers (`host[:port]`, comma separated, `https://` to force TLS).
    pub cdn_servers: String,
    pub archive_enabled: bool,
    /// Folder for the local manifest/key archive; empty means `<dataDir>/archive`.
    pub archive_dir: String,
    /// Extra HTTP headers for manifest sources (not exposed in settings).
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            manifest_url_template: String::new(),
            manifest_url_templates: Vec::new(),
            use_steamtools_fallback: false,
            branch: DEFAULT_BRANCH.to_owned(),
            branch_password: String::new(),
            os: DEFAULT_OS.to_owned(),
            osarch: DEFAULT_ARCH.to_owned(),
            language: DEFAULT_LANGUAGE.to_owned(),
            all_languages: false,
            include_dlc: true,
            concurrency: DEFAULT_CONCURRENCY,
            custom_auth_header: String::new(),
            hubcap_api_key: String::new(),
            cdn_servers: String::new(),
            archive_enabled: true,
            archive_dir: String::new(),
            headers: BTreeMap::new(),
        }
    }
}

impl Config {
    /// All manifest templates in order, trimmed, without blanks or duplicates.
    pub fn effective_templates(&self) -> Vec<String> {
        let mut out = Vec::new();
        for raw in self
            .manifest_url_templates
            .iter()
            .chain(std::iter::once(&self.manifest_url_template))
        {
            let url = raw.trim();
            if !url.is_empty() && !out.iter().any(|known| known == url) {
                out.push(url.to_owned());
            }
        }
        out
    }

    /// Custom CDN servers as `host[:port]` strings (scheme kept for the caller).
    pub fn cdn_server_list(&self) -> Vec<String> {
        self.cdn_servers
            .split(',')
            .map(str::trim)
            .filter(|entry| !entry.is_empty())
            .map(str::to_owned)
            .collect()
    }

    /// Trims and fills defaults so an old or partial settings file stays usable.
    pub fn normalized(mut self) -> Self {
        self.normalize_in_place();
        self
    }

    fn normalize_in_place(&mut self) {
        self.manifest_url_template = self.manifest_url_template.trim().to_owned();
        self.manifest_url_templates = self
            .manifest_url_templates
            .iter()
            .map(|url| url.trim().to_owned())
            .filter(|url| !url.is_empty())
            .collect();
        if self.branch.trim().is_empty() {
            self.branch = DEFAULT_BRANCH.to_owned();
        } else {
            self.branch = self.branch.trim().to_owned();
        }
        if self.os.trim().is_empty() {
            self.os = DEFAULT_OS.to_owned();
        } else {
            self.os = self.os.trim().to_owned();
        }
        if self.osarch.trim().is_empty() {
            self.osarch = DEFAULT_ARCH.to_owned();
        } else {
            self.osarch = self.osarch.trim().to_owned();
        }
        if self.language.trim().is_empty() {
            self.language = DEFAULT_LANGUAGE.to_owned();
        } else {
            self.language = self.language.trim().to_owned();
        }
        if self.concurrency == 0 {
            self.concurrency = DEFAULT_CONCURRENCY;
        }
        self.concurrency = self.concurrency.clamp(1, MAX_CONCURRENCY);
        self.custom_auth_header = self.custom_auth_header.trim().to_owned();
        self.hubcap_api_key = self.hubcap_api_key.trim().to_owned();
        self.cdn_servers = self.cdn_servers.trim().to_owned();
        self.archive_dir = self.archive_dir.trim().to_owned();
    }

    /// Loads the effective config from `LAPIS_EXTENSION_CONFIG` (else `<data_dir>/config.json`
    /// when present) and overlays secrets from `LAPIS_EXTENSION_SECRETS`. Missing files use
    /// the defaults.
    pub fn load_from_env(data_dir: &Path) -> Result<Self, String> {
        let env_path = std::env::var_os(CONFIG_VARIABLE).filter(|value| !value.is_empty());
        let config_path = match env_path {
            Some(path) => Some(std::path::PathBuf::from(path)),
            None => {
                let own = data_dir.join("config.json");
                own.is_file().then_some(own)
            }
        };
        let mut config = match config_path {
            Some(path) => {
                let raw = std::fs::read(&path)
                    .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
                serde_json::from_slice::<Config>(&raw)
                    .map_err(|e| format!("invalid config JSON in {}: {e}", path.display()))?
            }
            None => Config::default(),
        };
        config.apply_secrets_env(std::env::var(SECRETS_VARIABLE).ok().as_deref());
        Ok(config.normalized())
    }

    fn apply_secrets_env(&mut self, raw: Option<&str>) {
        let Some(raw) = raw.map(str::trim).filter(|text| !text.is_empty()) else {
            return;
        };
        let Ok(secrets) = serde_json::from_str::<BTreeMap<String, String>>(raw) else {
            return;
        };
        if let Some(value) = secrets.get("/branch_password").filter(|v| !v.is_empty()) {
            self.branch_password.clone_from(value);
        }
        if let Some(value) = secrets.get("/custom_auth_header").filter(|v| !v.is_empty()) {
            self.custom_auth_header.clone_from(value);
        }
        if let Some(value) = secrets.get("/hubcap_api_key").filter(|v| !v.is_empty()) {
            self.hubcap_api_key.clone_from(value);
        }
    }

    /// Local archive folder for this data dir, or `None` when archiving is off.
    pub fn archive_dir_for(&self, data_dir: &Path) -> Option<std::path::PathBuf> {
        if !self.archive_enabled {
            return None;
        }
        if self.archive_dir.is_empty() {
            Some(data_dir.join("archive"))
        } else {
            Some(std::path::PathBuf::from(&self.archive_dir))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_ship_without_sources() {
        let config = Config::default();
        assert!(config.effective_templates().is_empty());
        assert!(!config.use_steamtools_fallback);
        assert!(config.archive_enabled);
        assert_eq!(config.archive_dir, "");
        assert_eq!(config.concurrency, 16);
    }

    #[test]
    fn templates_are_trimmed_deduped_and_keep_order() {
        let config = Config {
            manifest_url_templates: vec![
                " https://a.example/{appId} ".into(),
                "".into(),
                "https://a.example/{appId}".into(),
                "https://b.example/{appId}".into(),
            ],
            manifest_url_template: "https://legacy.example/{appId}".into(),
            ..Config::default()
        };
        assert_eq!(
            config.effective_templates(),
            vec![
                "https://a.example/{appId}",
                "https://b.example/{appId}",
                "https://legacy.example/{appId}"
            ]
        );
    }

    #[test]
    fn normalization_clamps_and_defaults() {
        let config = Config {
            branch: "  ".into(),
            os: "".into(),
            osarch: "".into(),
            language: "".into(),
            concurrency: 0,
            ..Config::default()
        }
        .normalized();
        assert_eq!(config.branch, "public");
        assert_eq!(config.os, "windows");
        assert_eq!(config.osarch, "64");
        assert_eq!(config.language, "english");
        assert_eq!(config.concurrency, 16);

        let high = Config {
            concurrency: 500,
            ..Config::default()
        }
        .normalized();
        assert_eq!(high.concurrency, 64);
    }

    #[test]
    fn secrets_override_secret_fields_only() {
        let mut config = Config::default();
        config.apply_secrets_env(Some(
            r#"{"/branch_password":"pw","/custom_auth_header":"Bearer x","/hubcap_api_key":"smm_1"}"#,
        ));
        assert_eq!(config.branch_password, "pw");
        assert_eq!(config.custom_auth_header, "Bearer x");
        assert_eq!(config.hubcap_api_key, "smm_1");
        config.apply_secrets_env(Some("not json"));
        assert_eq!(config.branch_password, "pw");
    }

    #[test]
    fn cdn_server_list_splits_and_trims() {
        let config = Config {
            cdn_servers: " cache.lan:8080 , https://cdn.example ".into(),
            ..Config::default()
        };
        assert_eq!(
            config.cdn_server_list(),
            vec!["cache.lan:8080", "https://cdn.example"]
        );
    }
}
