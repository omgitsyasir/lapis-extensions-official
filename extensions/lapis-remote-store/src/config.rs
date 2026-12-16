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

    /// Checks the fields without any I/O: the first of [`BackendConfig::problems`].
    pub fn validate(&self) -> Result<()> {
        match self.problems().into_iter().next() {
            Some((_, message)) => Err(StoreError::config(message)),
            None => Ok(()),
        }
    }

    /// Every field problem, without any I/O: the camelCase field name (`bucket`, `region`,
    /// `accessKeyId`, `endpoint`, `username`, `root`, `clientId`) and a message.
    pub fn problems(&self) -> Vec<(&'static str, String)> {
        let mut out = Vec::new();
        match self {
            BackendConfig::S3 {
                bucket,
                region,
                endpoint,
                access_key_id,
                ..
            } => {
                non_empty(&mut out, "bucket", bucket);
                non_empty(&mut out, "region", region);
                non_empty(&mut out, "accessKeyId", access_key_id);
                if let Some(endpoint) = endpoint {
                    http_url(&mut out, "endpoint", endpoint);
                }
            }
            BackendConfig::Gdrive { client_id, .. }
            | BackendConfig::Onedrive { client_id, .. }
            | BackendConfig::Dropbox { client_id, .. } => {
                if let Some(id) = client_id.as_deref().filter(|v| !v.trim().is_empty()) {
                    client_id_shape(&mut out, id);
                }
            }
            BackendConfig::Webdav {
                endpoint, username, ..
            } => {
                let empty = endpoint.trim().is_empty();
                non_empty(&mut out, "endpoint", endpoint);
                non_empty(&mut out, "username", username);
                if !empty {
                    if let Some(url) = http_url(&mut out, "endpoint", endpoint) {
                        let local =
                            matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"));
                        if url.scheme() == "http" && !local {
                            out.push((
                                "endpoint",
                                "WebDAV endpoint must use https (plain http only for localhost)"
                                    .to_owned(),
                            ));
                        }
                    }
                }
            }
            BackendConfig::Fs { root } => non_empty(&mut out, "root", root),
            BackendConfig::Memory => {}
        }
        let root = self.effective_root();
        if root.split(['/', '\\']).any(|segment| segment == "..") {
            out.push(("root", "root must not contain '..'".to_owned()));
        }
        out
    }
}

type Problems = Vec<(&'static str, String)>;

fn non_empty(out: &mut Problems, field: &'static str, value: &str) {
    if value.trim().is_empty() {
        out.push((field, format!("{field} is empty")));
    }
}

fn client_id_shape(out: &mut Problems, value: &str) {
    let value = value.trim();
    if value.len() > 256 {
        out.push(("clientId", "clientId is longer than 256 bytes".to_owned()));
    } else if value.chars().any(|c| c.is_whitespace() || c.is_control()) {
        out.push((
            "clientId",
            "clientId contains whitespace or control characters".to_owned(),
        ));
    }
}

fn http_url(out: &mut Problems, field: &'static str, value: &str) -> Option<url::Url> {
    match url::Url::parse(value) {
        Ok(url) if matches!(url.scheme(), "http" | "https") && url.host_str().is_some() => {
            Some(url)
        }
        _ => {
            out.push((field, format!("{field} is not an http(s) URL")));
            None
        }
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
#[path = "config_tests.rs"]
mod tests;
