//! OAuth 2.0 authorization-code flow with PKCE and a loopback redirect, for the drive
//! backends. Only the refresh token (and the client id it was issued to) is kept; OpenDAL
//! refreshes access tokens itself.
//!
//! Client ids come from the host, or from the user's `backend.clientId` override (see
//! [`client`]); nothing is compiled into the extension.

pub mod client;
pub mod loopback;
pub mod pkce;
pub mod token;

use serde::{Deserialize, Serialize};
use url::Url;

use crate::config::BackendConfig;
use crate::secrets::{SecretStore, OAUTH_CLIENT_ID, REFRESH_TOKEN};
use crate::{Result, StoreError};

pub use client::{resolve_client, ClientSource, HostOauthClient, HostOauthClients, ResolvedClient};

/// An OAuth provider; its JSON name is the backend type it serves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Provider {
    #[serde(rename = "gdrive")]
    Google,
    #[serde(rename = "onedrive")]
    Microsoft,
    #[serde(rename = "dropbox")]
    Dropbox,
}

impl Provider {
    /// The JSON name: `gdrive`, `onedrive` or `dropbox`.
    pub fn as_str(self) -> &'static str {
        match self {
            Provider::Google => "gdrive",
            Provider::Microsoft => "onedrive",
            Provider::Dropbox => "dropbox",
        }
    }

    pub fn for_backend(cfg: &BackendConfig) -> Option<Provider> {
        match cfg {
            BackendConfig::Gdrive { .. } => Some(Provider::Google),
            BackendConfig::Onedrive { .. } => Some(Provider::Microsoft),
            BackendConfig::Dropbox { .. } => Some(Provider::Dropbox),
            _ => None,
        }
    }

    pub fn auth_endpoint(self) -> &'static str {
        match self {
            Provider::Google => "https://accounts.google.com/o/oauth2/v2/auth",
            Provider::Microsoft => "https://login.microsoftonline.com/common/oauth2/v2.0/authorize",
            Provider::Dropbox => "https://www.dropbox.com/oauth2/authorize",
        }
    }

    /// The same endpoints OpenDAL 0.57 refreshes against.
    pub fn token_endpoint(self) -> &'static str {
        match self {
            Provider::Google => "https://oauth2.googleapis.com/token",
            Provider::Microsoft => "https://login.microsoftonline.com/common/oauth2/v2.0/token",
            Provider::Dropbox => "https://api.dropboxapi.com/oauth2/token",
        }
    }

    pub fn default_scope(self) -> Option<&'static str> {
        match self {
            Provider::Google => Some("https://www.googleapis.com/auth/drive.file"),
            Provider::Microsoft => Some("Files.ReadWrite offline_access"),
            Provider::Dropbox => None,
        }
    }

    /// Extra query parameters that make the provider issue a refresh token.
    pub fn extra_params(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Provider::Google => &[("access_type", "offline"), ("prompt", "consent")],
            Provider::Microsoft => &[],
            Provider::Dropbox => &[("token_access_type", "offline")],
        }
    }

    pub fn redirect_host(self) -> &'static str {
        match self {
            Provider::Google | Provider::Dropbox => "127.0.0.1",
            Provider::Microsoft => "localhost",
        }
    }

    /// Dropbox needs an exactly registered redirect URI, so its port is fixed.
    pub fn default_port(self) -> Option<u16> {
        match self {
            Provider::Dropbox => Some(53682),
            _ => None,
        }
    }
}

/// Everything the caller keeps between opening the browser and exchanging the code.
#[derive(Clone)]
pub struct AuthorizationRequest {
    pub url: Url,
    pub state: String,
    pub verifier: String,
    pub redirect_uri: String,
}

impl std::fmt::Debug for AuthorizationRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AuthorizationRequest")
            .field("url", &self.url.as_str())
            .field("state", &self.state)
            .field("verifier", &"<redacted>")
            .field("redirect_uri", &self.redirect_uri)
            .finish()
    }
}

/// The browser URL; `scope` overrides the provider default.
pub fn build_authorization_url(
    provider: Provider,
    client_id: &str,
    redirect_uri: &str,
    scope: Option<&str>,
    state: &str,
    challenge: &str,
) -> Result<Url> {
    if client_id.trim().is_empty() {
        return Err(StoreError::config("clientId is empty"));
    }
    let mut url = Url::parse(provider.auth_endpoint())
        .map_err(|_| StoreError::config("authorization endpoint is not a URL"))?;
    {
        let mut q = url.query_pairs_mut();
        q.append_pair("response_type", "code")
            .append_pair("client_id", client_id)
            .append_pair("redirect_uri", redirect_uri);
        if let Some(scope) = scope.or(provider.default_scope()) {
            q.append_pair("scope", scope);
        }
        q.append_pair("state", state)
            .append_pair("code_challenge", challenge)
            .append_pair("code_challenge_method", "S256");
        for (k, v) in provider.extra_params() {
            q.append_pair(k, v);
        }
    }
    Ok(url)
}

/// A fresh state and PKCE pair, and the URL that uses them.
pub fn authorization_request(
    provider: Provider,
    client_id: &str,
    redirect_uri: &str,
    scope: Option<&str>,
) -> Result<AuthorizationRequest> {
    let state = pkce::random_token()?;
    let pair = pkce::generate()?;
    let url = build_authorization_url(
        provider,
        client_id,
        redirect_uri,
        scope,
        &state,
        &pair.challenge,
    )?;
    Ok(AuthorizationRequest {
        url,
        state,
        verifier: pair.verifier,
        redirect_uri: redirect_uri.to_owned(),
    })
}

/// [`authorization_request`] for a resolved client, with the provider's default scope
/// (`drive.file` for Google).
pub fn authorization_request_for(
    client: &ResolvedClient,
    redirect_uri: &str,
) -> Result<AuthorizationRequest> {
    authorization_request(client.provider, &client.client_id, redirect_uri, None)
}

/// Stores the refresh token and the client id it was issued to for `remote_id`. The client
/// secret is never written: the host's is not persisted, and the user's override secret is
/// already the user's own secret.
pub fn save_tokens(
    secrets: &dyn SecretStore,
    remote_id: &str,
    tokens: &token::TokenSet,
    client: &ResolvedClient,
) -> Result<()> {
    secrets.set(remote_id, REFRESH_TOKEN, &tokens.refresh_token)?;
    secrets.set(remote_id, OAUTH_CLIENT_ID, &client.client_id)?;
    Ok(())
}
