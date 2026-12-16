//! The OAuth client a drive backend authorizes and refreshes with. The host supplies one per
//! provider (the Lapis launcher ships Lapis's registered ids, other hosts bring their own);
//! the user's `backend.clientId` is an optional advanced override. Nothing is compiled in.

use serde::{Deserialize, Serialize};

use super::Provider;
use crate::config::BackendConfig;
use crate::{Result, StoreError};

const MAX_CLIENT_ID: usize = 256;
const MAX_CLIENT_SECRET: usize = 512;

/// The host's OAuth clients, keyed by provider. JSON:
/// `{"gdrive":{"clientId":"…","clientSecret":"…"},"dropbox":{"clientId":"…"}}`. The host lists
/// only the providers it has ids for; unknown keys are ignored.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostOauthClients {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gdrive: Option<HostOauthClient>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub onedrive: Option<HostOauthClient>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dropbox: Option<HostOauthClient>,
}

impl HostOauthClients {
    /// The entry for `provider`, if the host has one.
    pub fn get(&self, provider: Provider) -> Option<&HostOauthClient> {
        match provider {
            Provider::Google => self.gdrive.as_ref(),
            Provider::Microsoft => self.onedrive.as_ref(),
            Provider::Dropbox => self.dropbox.as_ref(),
        }
    }
}

/// One host-supplied OAuth client. JSON: `{"clientId":"…","clientSecret":"…"}`; unknown fields
/// are ignored. Installed-app client secrets are not confidential, but `Debug` still hides it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostOauthClient {
    pub client_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_secret: Option<String>,
}

fn shown(v: &Option<String>) -> &'static str {
    if v.is_some() {
        "<set>"
    } else {
        "<unset>"
    }
}

impl std::fmt::Debug for HostOauthClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HostOauthClient")
            .field("client_id", &self.client_id)
            .field("client_secret", &shown(&self.client_secret))
            .finish()
    }
}

impl HostOauthClient {
    /// Checks the shape; error messages never contain the values.
    pub fn validate(&self) -> Result<()> {
        let bad = |what: String| Err(StoreError::bad_request(format!("the OAuth client {what}")));
        let id = self.client_id.trim();
        if id.is_empty() {
            return bad("id is empty".into());
        }
        if id.len() > MAX_CLIENT_ID {
            return bad(format!("id is longer than {MAX_CLIENT_ID} bytes"));
        }
        if self
            .client_id
            .chars()
            .any(|c| c.is_whitespace() || c.is_control())
        {
            return bad("id contains whitespace or control characters".into());
        }
        if let Some(secret) = &self.client_secret {
            if secret.trim().is_empty() {
                return bad("secret is empty".into());
            }
            if secret.len() > MAX_CLIENT_SECRET {
                return bad(format!("secret is longer than {MAX_CLIENT_SECRET} bytes"));
            }
            if secret.chars().any(char::is_control) {
                return bad("secret contains control characters".into());
            }
        }
        Ok(())
    }
}

/// Where a resolved client came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClientSource {
    Host,
    User,
}

/// The client a backend uses: either the host's or the user's override, never a mix.
#[derive(Clone, PartialEq, Eq)]
pub struct ResolvedClient {
    pub provider: Provider,
    pub client_id: String,
    pub client_secret: Option<String>,
    pub source: ClientSource,
}

impl std::fmt::Debug for ResolvedClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ResolvedClient")
            .field("provider", &self.provider)
            .field("client_id", &self.client_id)
            .field("client_secret", &shown(&self.client_secret))
            .field("source", &self.source)
            .finish()
    }
}

/// The client for `cfg`: `None` for backends without OAuth; the user's override
/// (`backend.clientId` with `user_client_secret`) when set, else the host's entry for the
/// provider (validated; entries for other providers are not looked at), else
/// `store.oauth-client-missing`.
pub fn resolve_client(
    cfg: &BackendConfig,
    user_client_secret: Option<&str>,
    host: &HostOauthClients,
) -> Result<Option<ResolvedClient>> {
    let Some(provider) = Provider::for_backend(cfg) else {
        return Ok(None);
    };
    if let Some(id) = cfg.user_client_id() {
        let secret = user_client_secret
            .filter(|v| !v.trim().is_empty())
            .map(str::to_owned);
        return Ok(Some(ResolvedClient {
            provider,
            client_id: id.to_owned(),
            client_secret: secret,
            source: ClientSource::User,
        }));
    }
    match host.get(provider) {
        Some(c) => {
            c.validate().map_err(|e| {
                StoreError::bad_request(format!("{}: {}", provider.as_str(), e.message))
            })?;
            Ok(Some(ResolvedClient {
                provider,
                client_id: c.client_id.trim().to_owned(),
                client_secret: c.client_secret.clone(),
                source: ClientSource::Host,
            }))
        }
        None => Err(missing(cfg.kind())),
    }
}

pub(crate) fn missing(kind: &str) -> StoreError {
    StoreError::oauth_client_missing(format!(
        "no OAuth client for {kind}: the host supplies none and backend.clientId is not set"
    ))
}
