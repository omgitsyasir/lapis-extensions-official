//! The flat instance config of the manifest's `remote.instanceSchema` (one form for every
//! backend, picked by `backend`) and its mapping to the library [`RemoteConfig`]. Members of
//! other backends are ignored. Problems are reported as JSON pointers (`data.paths`).

use std::collections::HashMap;

use serde_json::{Map, Value};
use zeroize::Zeroizing;

use crate::config::{BackendConfig, EncryptionMode, RemoteConfig};
use crate::secrets::{CLIENT_SECRET, S3_SECRET_KEY, WEBDAV_PASSWORD};

/// The `format: "secret"` members of the instance schema, sorted.
pub const SECRET_POINTERS: [&str; 3] = ["/clientSecret", "/password", "/secretAccessKey"];

/// The backends a user may pick (`memory` is for tests only).
pub const BACKENDS: [&str; 6] = ["s3", "gdrive", "onedrive", "dropbox", "webdav", "fs"];

/// The library secret name an engine-held pointer stands for.
pub(crate) fn secret_name(pointer: &str) -> Option<&'static str> {
    match pointer {
        "/secretAccessKey" => Some(S3_SECRET_KEY),
        "/password" => Some(WEBDAV_PASSWORD),
        "/clientSecret" => Some(CLIENT_SECRET),
        _ => None,
    }
}

/// Engine-held instance secrets by library name; values are wiped on drop.
pub(crate) type EngineSecrets = HashMap<&'static str, Zeroizing<String>>;

/// `configure.secrets`: string values of known pointers; everything else is ignored.
pub(crate) fn parse_secrets(secrets: Option<&Value>) -> EngineSecrets {
    let mut out = EngineSecrets::new();
    if let Some(map) = secrets.and_then(Value::as_object) {
        for (pointer, value) in map {
            if let (Some(name), Some(text)) = (secret_name(pointer), value.as_str()) {
                out.insert(name, Zeroizing::new(text.to_owned()));
            }
        }
    }
    out
}

/// Why a config was refused: the first message and every pointer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Invalid {
    pub message: String,
    pub paths: Vec<String>,
}

struct Reader<'a> {
    map: &'a Map<String, Value>,
    problems: Vec<(String, String)>,
}

impl Reader<'_> {
    fn problem(&mut self, field: &str, message: String) {
        self.problems.push((format!("/{field}"), message));
    }

    /// An optional string; blank counts as absent.
    fn opt(&mut self, field: &str) -> Option<String> {
        match self.map.get(field) {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) if s.trim().is_empty() => None,
            Some(Value::String(s)) => Some(s.clone()),
            Some(_) => {
                self.problem(field, format!("{field} must be a string"));
                None
            }
        }
    }

    /// A required string; missing or mistyped is a problem (blank is left to the library).
    fn req(&mut self, field: &str) -> String {
        match self.map.get(field) {
            Some(Value::String(s)) => s.clone(),
            None | Some(Value::Null) => {
                self.problem(field, format!("{field} is empty"));
                String::new()
            }
            Some(_) => {
                self.problem(field, format!("{field} must be a string"));
                String::new()
            }
        }
    }

    fn flag(&mut self, field: &str) -> bool {
        match self.map.get(field) {
            None | Some(Value::Null) => false,
            Some(Value::Bool(b)) => *b,
            Some(_) => {
                self.problem(field, format!("{field} must be true or false"));
                false
            }
        }
    }
}

/// The JSON pointers a flat instance config is refused for (empty when it is accepted), as
/// `configure` answers them in `data.paths`.
#[doc(hidden)]
pub fn config_problems(config: &Value) -> Vec<String> {
    parse_config("check", config)
        .err()
        .map(|i| i.paths)
        .unwrap_or_default()
}

/// Parses and validates a flat instance config for `remote_id`.
pub(crate) fn parse_config(remote_id: &str, config: &Value) -> Result<RemoteConfig, Invalid> {
    let Some(map) = config.as_object() else {
        return Err(Invalid {
            message: "config must be an object".to_owned(),
            paths: vec![String::new()],
        });
    };
    let mut r = Reader {
        map,
        problems: Vec::new(),
    };
    let encryption = match map.get("encryption") {
        None | Some(Value::Null) => EncryptionMode::default(),
        Some(Value::String(s)) if s == "none" => EncryptionMode::None,
        Some(Value::String(s)) if s == EncryptionMode::default().as_str() => {
            EncryptionMode::default()
        }
        Some(_) => {
            r.problem("encryption", "encryption is not supported".to_owned());
            EncryptionMode::default()
        }
    };
    let backend = match map.get("backend").and_then(Value::as_str) {
        Some("s3") => Some(BackendConfig::S3 {
            bucket: r.req("bucket"),
            region: r.req("region"),
            endpoint: r.opt("endpoint"),
            root: r.opt("root"),
            virtual_host_style: r.flag("virtualHostStyle"),
            access_key_id: r.req("accessKeyId"),
        }),
        Some("gdrive") => Some(BackendConfig::Gdrive {
            root: r.opt("root"),
            client_id: r.opt("clientId"),
        }),
        Some("onedrive") => Some(BackendConfig::Onedrive {
            root: r.opt("root"),
            client_id: r.opt("clientId"),
        }),
        Some("dropbox") => Some(BackendConfig::Dropbox {
            root: r.opt("root"),
            client_id: r.opt("clientId"),
        }),
        Some("webdav") => Some(BackendConfig::Webdav {
            endpoint: r.req("endpoint"),
            username: r.req("username"),
            root: r.opt("root"),
        }),
        Some("fs") => Some(BackendConfig::Fs {
            root: r.req("root"),
        }),
        _ => {
            r.problem(
                "backend",
                "backend is not one of the supported storages".to_owned(),
            );
            None
        }
    };
    let mut problems = r.problems;
    if let Some(backend) = &backend {
        for (field, message) in backend.problems() {
            let pointer = format!("/{field}");
            if !problems.iter().any(|(p, _)| *p == pointer) {
                problems.push((pointer, message));
            }
        }
    }
    match (backend, problems.first()) {
        (Some(backend), None) => Ok(RemoteConfig {
            remote_id: remote_id.to_owned(),
            backend,
            encryption,
        }),
        (_, first) => {
            let message = first.map_or_else(String::new, |(_, m)| m.clone());
            let mut paths: Vec<String> = problems.into_iter().map(|(p, _)| p).collect();
            paths.dedup();
            Err(Invalid { message, paths })
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn paths(config: Value) -> Vec<String> {
        parse_config("r1", &config).unwrap_err().paths
    }

    #[test]
    fn valid_configs_per_backend() {
        let ok = |c: Value| parse_config("r1", &c).unwrap();
        let s3 = ok(json!({"backend": "s3", "bucket": "b", "region": "auto",
            "accessKeyId": "k", "username": "ignored", "endpoint": "https://x.example"}));
        assert_eq!(s3.backend.kind(), "s3");
        assert_eq!(s3.encryption, EncryptionMode::XChaCha20Poly1305Argon2id);
        for kind in ["gdrive", "onedrive", "dropbox"] {
            let cfg = ok(json!({"backend": kind, "bucket": "ignored", "clientId": ""}));
            assert_eq!(cfg.backend.user_client_id(), None);
        }
        let dav = ok(
            json!({"backend": "webdav", "endpoint": "https://dav.example",
            "username": "u", "encryption": "none"}),
        );
        assert_eq!(dav.encryption, EncryptionMode::None);
        assert_eq!(
            ok(json!({"backend": "fs", "root": "/mnt/nas"}))
                .backend
                .kind(),
            "fs"
        );
    }

    #[test]
    fn problems_become_pointers() {
        assert_eq!(
            paths(json!({"backend": "s3", "bucket": "", "region": "r", "accessKeyId": "k"})),
            ["/bucket"]
        );
        assert_eq!(
            paths(json!({"backend": "s3"})),
            ["/bucket", "/region", "/accessKeyId"]
        );
        assert_eq!(paths(json!({"backend": "memory"})), ["/backend"]);
        assert_eq!(paths(json!({"bucket": "photos"})), ["/backend"]);
        assert_eq!(
            paths(json!({"backend": "fs", "root": "/x", "encryption": "rot13"})),
            ["/encryption"]
        );
        assert_eq!(
            paths(json!({"backend": "webdav", "endpoint": "http://dav.example", "username": 3})),
            ["/username", "/endpoint"]
        );
        assert_eq!(
            paths(json!({"backend": "gdrive", "clientId": "a b"})),
            ["/clientId"]
        );
        assert_eq!(
            paths(json!({"backend": "fs", "root": "/a/../b"})),
            ["/root"]
        );
        assert_eq!(paths(json!({"backend": "fs"})), ["/root"]);
        assert_eq!(paths(json!("fs")), [""]);
    }

    #[test]
    fn secrets_by_pointer() {
        let s = parse_secrets(Some(&json!({"/secretAccessKey": "a", "/password": 3,
            "/other": "x", "/clientSecret": "c"})));
        assert_eq!(s.len(), 2);
        assert_eq!(s[S3_SECRET_KEY].as_str(), "a");
        assert_eq!(s[CLIENT_SECRET].as_str(), "c");
        let mut sorted = SECRET_POINTERS;
        sorted.sort_unstable();
        assert_eq!(sorted, SECRET_POINTERS);
        assert!(SECRET_POINTERS.iter().all(|p| secret_name(p).is_some()));
    }
}
