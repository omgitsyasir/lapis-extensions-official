//! Typed remote configuration (JSON, camelCase). Secrets never live here; they are kept
//! in a [`SecretStore`](crate::SecretStore) under the names [`BackendConfig::required_secrets`] lists.

use serde::{Deserialize, Serialize};

use crate::secrets::{
    CLIENT_SECRET, OAUTH_CLIENT_ID, REFRESH_TOKEN, S3_SECRET_KEY, WEBDAV_PASSWORD,
};
use crate::{Result, StoreError};

/// One configured remote.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteConfig {
    pub remote_id: String,
    pub backend: BackendConfig,
    #[serde(default)]
    pub encryption: EncryptionMode,
}

/// Client-side encryption; on unless `none` is chosen explicitly.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum EncryptionMode {
    #[default]
    #[serde(rename = "xchacha20poly1305-argon2id")]
    XChaCha20Poly1305Argon2id,
    #[serde(rename = "none")]
    None,
}

impl EncryptionMode {
    pub fn as_str(self) -> &'static str {
        match self {
            EncryptionMode::XChaCha20Poly1305Argon2id => "xchacha20poly1305-argon2id",
            EncryptionMode::None => "none",
        }
    }

    pub fn is_encrypted(self) -> bool {
        self == EncryptionMode::XChaCha20Poly1305Argon2id
    }
}

/// Where the data lives. The JSON `type` is `s3`, `gdrive`, `onedrive`, `dropbox`,
/// `webdav`, `fs` or `memory`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum BackendConfig {
    S3 {
        bucket: String,
        region: String,
        #[serde(default)]
        endpoint: Option<String>,
        #[serde(default)]
        root: Option<String>,
        #[serde(default)]
        virtual_host_style: bool,
        access_key_id: String,
    },
    Gdrive {
        #[serde(default)]
        root: Option<String>,
        /// Advanced override of the host-supplied OAuth client; blank counts as unset.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        client_id: Option<String>,
    },
    Onedrive {
        #[serde(default)]
        root: Option<String>,
        /// Advanced override of the host-supplied OAuth client; blank counts as unset.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        client_id: Option<String>,
    },
    Dropbox {
        #[serde(default)]
        root: Option<String>,
        /// Advanced override of the host-supplied OAuth client; blank counts as unset.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        client_id: Option<String>,
    },
    Webdav {
        endpoint: String,
        username: String,
        #[serde(default)]
        root: Option<String>,
    },
    Fs {
        root: String,
    },
    Memory,
}

impl BackendConfig {
    pub fn kind(&self) -> &'static str {
        match self {
            BackendConfig::S3 { .. } => "s3",
            BackendConfig::Gdrive { .. } => "gdrive",
            BackendConfig::Onedrive { .. } => "onedrive",
            BackendConfig::Dropbox { .. } => "dropbox",
            BackendConfig::Webdav { .. } => "webdav",
            BackendConfig::Fs { .. } => "fs",
            BackendConfig::Memory => "memory",
        }
    }

    /// The configured root, or the per-backend default.
    pub fn effective_root(&self) -> String {
        let or = |root: &Option<String>, default: &str| {
            root.clone().unwrap_or_else(|| default.to_owned())
        };
        match self {
            BackendConfig::S3 { root, .. } => or(root, "/"),
            BackendConfig::Gdrive { root, .. } => or(root, "/Lapis"),
            BackendConfig::Onedrive { root, .. } => or(root, "/Apps/Lapis"),
            BackendConfig::Dropbox { root, .. } => or(root, "/"),
            BackendConfig::Webdav { root, .. } => or(root, "/"),
            BackendConfig::Fs { root } => root.clone(),
            BackendConfig::Memory => "/".to_owned(),
        }
    }

    /// The secret names this backend may read.
    pub fn required_secrets(&self) -> &'static [&'static str] {
        match self {
            BackendConfig::S3 { .. } => &[S3_SECRET_KEY],
            BackendConfig::Gdrive { .. }
            | BackendConfig::Onedrive { .. }
            | BackendConfig::Dropbox { .. } => &[REFRESH_TOKEN, CLIENT_SECRET, OAUTH_CLIENT_ID],
            BackendConfig::Webdav { .. } => &[WEBDAV_PASSWORD],
            BackendConfig::Fs { .. } | BackendConfig::Memory => &[],
        }
    }

    /// The user's OAuth client id override (trimmed), if set and not blank; `None` for
    /// backends without OAuth.
    pub fn user_client_id(&self) -> Option<&str> {
        match self {
            BackendConfig::Gdrive { client_id, .. }
            | BackendConfig::Onedrive { client_id, .. }
            | BackendConfig::Dropbox { client_id, .. } => client_id
                .as_deref()
                .map(str::trim)
                .filter(|v| !v.is_empty()),
            _ => None,
        }
    }

    /// Checks the fields without any I/O.
    pub fn validate(&self) -> Result<()> {
        match self {
            BackendConfig::S3 {
                bucket,
                region,
                endpoint,
                access_key_id,
                ..
            } => {
                non_empty("bucket", bucket)?;
                non_empty("region", region)?;
                non_empty("accessKeyId", access_key_id)?;
                if let Some(endpoint) = endpoint {
                    http_url("endpoint", endpoint)?;
                }
            }
            BackendConfig::Gdrive { client_id, .. }
            | BackendConfig::Onedrive { client_id, .. }
            | BackendConfig::Dropbox { client_id, .. } => {
                if let Some(id) = client_id.as_deref().filter(|v| !v.trim().is_empty()) {
                    client_id_shape(id)?;
                }
            }
            BackendConfig::Webdav {
                endpoint, username, ..
            } => {
                non_empty("endpoint", endpoint)?;
                non_empty("username", username)?;
                let url = http_url("endpoint", endpoint)?;
                let local = matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"));
                if url.scheme() == "http" && !local {
                    return Err(StoreError::config(
                        "WebDAV endpoint must use https (plain http only for localhost)",
                    ));
                }
            }
            BackendConfig::Fs { root } => non_empty("root", root)?,
            BackendConfig::Memory => {}
        }
        let root = self.effective_root();
        if root.split(['/', '\\']).any(|segment| segment == "..") {
            return Err(StoreError::config("root must not contain '..'"));
        }
        Ok(())
    }
}

fn non_empty(field: &str, value: &str) -> Result<()> {
    if value.trim().is_empty() {
        return Err(StoreError::config(format!("{field} is empty")));
    }
    Ok(())
}

fn client_id_shape(value: &str) -> Result<()> {
    let value = value.trim();
    if value.len() > 256 {
        return Err(StoreError::config("clientId is longer than 256 bytes"));
    }
    if value.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(StoreError::config(
            "clientId contains whitespace or control characters",
        ));
    }
    Ok(())
}

fn http_url(field: &str, value: &str) -> Result<url::Url> {
    match url::Url::parse(value) {
        Ok(url) if matches!(url.scheme(), "http" | "https") && url.host_str().is_some() => Ok(url),
        _ => Err(StoreError::config(format!("{field} is not an http(s) URL"))),
    }
}

/// Checks a remote, device or batch id: 1 to 64 of `[A-Za-z0-9_-]`.
pub fn validate_id(kind: &str, id: &str) -> Result<()> {
    let ok = (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    if ok {
        Ok(())
    } else {
        Err(StoreError::bad_request(format!(
            "{kind} id must be 1 to 64 of A-Z a-z 0-9 _ -"
        )))
    }
}

pub fn validate_remote_id(id: &str) -> Result<()> {
    validate_id("remote", id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encryption_defaults_to_on() {
        let cfg: RemoteConfig =
            serde_json::from_str(r#"{"remoteId":"r","backend":{"type":"memory"}}"#).unwrap();
        assert_eq!(cfg.encryption, EncryptionMode::XChaCha20Poly1305Argon2id);
        let json = serde_json::to_value(&cfg).unwrap();
        assert_eq!(json["encryption"], "xchacha20poly1305-argon2id");
    }

    #[test]
    fn every_variant_round_trips() {
        let all = [
            r#"{"type":"s3","bucket":"b","region":"auto","endpoint":"https://x.example","root":"/l","virtualHostStyle":true,"accessKeyId":"k"}"#,
            r#"{"type":"gdrive","root":null,"clientId":"c"}"#,
            r#"{"type":"gdrive","root":null}"#,
            r#"{"type":"onedrive","root":"/Apps/Lapis","clientId":"c"}"#,
            r#"{"type":"dropbox","root":null,"clientId":"c"}"#,
            r#"{"type":"webdav","endpoint":"https://dav.example","username":"u","root":null}"#,
            r#"{"type":"fs","root":"/mnt/nas"}"#,
            r#"{"type":"memory"}"#,
        ];
        for text in all {
            let cfg: BackendConfig = serde_json::from_str(text).unwrap();
            let back: serde_json::Value = serde_json::to_value(&cfg).unwrap();
            let want: serde_json::Value = serde_json::from_str(text).unwrap();
            assert_eq!(back, want, "{text}");
        }
    }

    #[test]
    fn ids() {
        assert!(validate_id("device", "a-B_9").is_ok());
        for bad in ["", "../x", "a b", &"x".repeat(65)] {
            assert!(validate_id("device", bad).is_err(), "{bad}");
        }
    }
}
