//! Exchanging the authorization code for tokens at the provider's token endpoint.

use std::future::Future;
use std::time::Duration;

use serde::Deserialize;

use super::Provider;
use crate::{Result, StoreError};

const MAX_BODY: usize = 64 * 1024;

/// A status code and body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub body: Vec<u8>,
}

/// Posts an `application/x-www-form-urlencoded` form. Tests use a fake.
pub trait HttpPost: Send + Sync {
    fn post_form(
        &self,
        url: &str,
        form: &[(String, String)],
    ) -> impl Future<Output = Result<HttpResponse>> + Send;
}

/// The real client: HTTPS only, 30 s timeout.
#[derive(Debug, Clone)]
pub struct ReqwestPost {
    client: reqwest::Client,
}

impl ReqwestPost {
    pub fn new() -> Result<Self> {
        let client = reqwest::Client::builder()
            .https_only(true)
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|e| StoreError::config(format!("HTTP client: {e}")))?;
        Ok(Self { client })
    }
}

fn request_error(e: reqwest::Error) -> StoreError {
    let (offline, e) = (e.is_connect() || e.is_timeout(), e.without_url());
    if offline {
        StoreError::offline(format!("token endpoint unreachable: {e}"))
    } else {
        StoreError::oauth(format!("token request failed: {e}"))
    }
}

impl HttpPost for ReqwestPost {
    async fn post_form(&self, url: &str, form: &[(String, String)]) -> Result<HttpResponse> {
        let body = url::form_urlencoded::Serializer::new(String::new())
            .extend_pairs(form)
            .finish();
        let mut response = self
            .client
            .post(url)
            .header("content-type", "application/x-www-form-urlencoded")
            .body(body)
            .send()
            .await
            .map_err(request_error)?;
        let status = response.status().as_u16();
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(request_error)? {
            body.extend_from_slice(&chunk);
            if body.len() > MAX_BODY {
                return Err(StoreError::oauth("token response is larger than 64 KiB"));
            }
        }
        Ok(HttpResponse { status, body })
    }
}

/// Tokens from the endpoint; `Debug` hides both tokens.
#[derive(Clone, PartialEq, Eq)]
pub struct TokenSet {
    pub refresh_token: String,
    pub access_token: Option<String>,
    pub expires_in: Option<u64>,
    pub scope: Option<String>,
}

impl std::fmt::Debug for TokenSet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TokenSet")
            .field("refresh_token", &"<redacted>")
            .field(
                "access_token",
                &self.access_token.as_ref().map(|_| "<redacted>"),
            )
            .field("expires_in", &self.expires_in)
            .field("scope", &self.scope)
            .finish()
    }
}

#[derive(Deserialize)]
struct Wire {
    refresh_token: Option<String>,
    access_token: Option<String>,
    expires_in: Option<u64>,
    scope: Option<String>,
    error: Option<String>,
    error_description: Option<String>,
}

pub fn parse_token_response(status: u16, body: &[u8]) -> Result<TokenSet> {
    let wire: Wire = serde_json::from_slice(body).map_err(|_| {
        StoreError::oauth(format!("token endpoint returned no JSON (HTTP {status})"))
    })?;
    if let Some(error) = wire.error {
        return Err(StoreError::oauth(match wire.error_description {
            Some(d) => format!("{error}: {d}"),
            None => error,
        }));
    }
    if !(200..300).contains(&status) {
        return Err(StoreError::oauth(format!("HTTP {status}")));
    }
    match wire.refresh_token {
        Some(refresh_token) if !refresh_token.is_empty() => Ok(TokenSet {
            refresh_token,
            access_token: wire.access_token,
            expires_in: wire.expires_in,
            scope: wire.scope,
        }),
        _ => Err(StoreError::oauth(
            "no refresh token; for Google revoke access and authorize again (prompt=consent)",
        )),
    }
}

/// Exchanges `code` (with the PKCE `verifier`) for tokens.
pub async fn exchange_code<H: HttpPost>(
    http: &H,
    provider: Provider,
    client_id: &str,
    client_secret: Option<&str>,
    code: &str,
    verifier: &str,
    redirect_uri: &str,
) -> Result<TokenSet> {
    let mut form: Vec<(String, String)> = [
        ("grant_type", "authorization_code"),
        ("code", code),
        ("redirect_uri", redirect_uri),
        ("client_id", client_id),
        ("code_verifier", verifier),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v.to_owned()))
    .collect();
    if let Some(cs) = client_secret {
        form.push(("client_secret".to_owned(), cs.to_owned()));
    }
    let response = http.post_form(provider.token_endpoint(), &form).await?;
    parse_token_response(response.status, &response.body)
}
