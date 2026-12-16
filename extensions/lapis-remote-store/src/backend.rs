//! Builds an OpenDAL [`Operator`] from a config and its secrets. Builders do no I/O: this
//! never connects, and nothing reads AWS environment variables or config files.

use opendal::{services, Operator};

use crate::config::BackendConfig;
use crate::oauth::client::missing;
use crate::oauth::{resolve_client, HostOauthClients, Provider, ResolvedClient};
use crate::secrets::{
    SecretStore, CLIENT_SECRET, OAUTH_CLIENT_ID, REFRESH_TOKEN, S3_SECRET_KEY, WEBDAV_PASSWORD,
};
use crate::{Result, StoreError};

/// The secrets a backend may need; `Debug` shows only whether each is set.
#[derive(Default, Clone)]
pub struct BackendSecrets {
    pub s3_secret_key: Option<String>,
    pub webdav_password: Option<String>,
    pub refresh_token: Option<String>,
    pub client_secret: Option<String>,
    /// The client id the refresh token was issued to; absent for older authorizations.
    pub oauth_client_id: Option<String>,
}

impl std::fmt::Debug for BackendSecrets {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let show = |v: &Option<String>| if v.is_some() { "<set>" } else { "<unset>" };
        f.debug_struct("BackendSecrets")
            .field("s3_secret_key", &show(&self.s3_secret_key))
            .field("webdav_password", &show(&self.webdav_password))
            .field("refresh_token", &show(&self.refresh_token))
            .field("client_secret", &show(&self.client_secret))
            .field("oauth_client_id", &show(&self.oauth_client_id))
            .finish()
    }
}

/// Reads exactly the secrets `cfg` needs.
pub fn load_secrets(
    secrets: &dyn SecretStore,
    remote_id: &str,
    cfg: &BackendConfig,
) -> Result<BackendSecrets> {
    let mut out = BackendSecrets::default();
    for name in cfg.required_secrets() {
        let value = secrets.get(remote_id, name)?;
        match *name {
            S3_SECRET_KEY => out.s3_secret_key = value,
            WEBDAV_PASSWORD => out.webdav_password = value,
            REFRESH_TOKEN => out.refresh_token = value,
            CLIENT_SECRET => out.client_secret = value,
            OAUTH_CLIENT_ID => out.oauth_client_id = value,
            _ => {}
        }
    }
    Ok(out)
}

fn need(value: &Option<String>, err: impl FnOnce() -> StoreError) -> Result<&str> {
    value.as_deref().filter(|v| !v.is_empty()).ok_or_else(err)
}

fn refresh_token(s: &BackendSecrets) -> Result<&str> {
    need(&s.refresh_token, || {
        StoreError::auth_required("not authorized yet; run the authorization flow")
    })
}

fn client_secret<'a>(cfg: &BackendConfig, c: &'a ResolvedClient) -> Result<&'a str> {
    need(&c.client_secret, || {
        StoreError::config(format!(
            "the OAuth client for {} has no client secret",
            cfg.kind()
        ))
    })
}

/// The client for a drive backend: present, for the right provider, and the one the stored
/// refresh token was issued to (if that is recorded).
fn oauth_client<'a>(
    cfg: &BackendConfig,
    s: &BackendSecrets,
    client: Option<&'a ResolvedClient>,
) -> Result<&'a ResolvedClient> {
    let client = client.ok_or_else(|| missing(cfg.kind()))?;
    if Provider::for_backend(cfg) != Some(client.provider) {
        return Err(StoreError::bad_request(format!(
            "the OAuth client is for {}, the backend is {}",
            client.provider.as_str(),
            cfg.kind()
        )));
    }
    refresh_token(s)?;
    if let Some(stored) = s.oauth_client_id.as_deref().filter(|v| !v.is_empty()) {
        if stored != client.client_id {
            return Err(StoreError::auth_required(
                "the refresh token was issued to a different OAuth client; authorize again",
            ));
        }
    }
    Ok(client)
}

/// [`resolve_client`] (the user's override, else the host's client) then [`build_operator`].
pub fn resolve_and_build(
    cfg: &BackendConfig,
    s: &BackendSecrets,
    host: &HostOauthClients,
) -> Result<Operator> {
    let client = resolve_client(cfg, s.client_secret.as_deref(), host)?;
    build_operator(cfg, s, client.as_ref())
}

/// Validates `cfg` and builds its operator (no layers). Drive backends need `client`.
pub fn build_operator(
    cfg: &BackendConfig,
    s: &BackendSecrets,
    client: Option<&ResolvedClient>,
) -> Result<Operator> {
    cfg.validate()?;
    let root = cfg.effective_root();
    let op = match cfg {
        BackendConfig::S3 {
            bucket,
            region,
            endpoint,
            virtual_host_style,
            access_key_id,
            ..
        } => {
            let secret = need(&s.s3_secret_key, || {
                StoreError::auth_required("S3 secret key is not set")
            })?;
            let mut b = services::S3::default()
                .bucket(bucket)
                .region(region)
                .root(&root)
                .access_key_id(access_key_id)
                .secret_access_key(secret)
                .disable_config_load()
                .disable_ec2_metadata();
            if let Some(e) = endpoint {
                b = b.endpoint(e);
            }
            if *virtual_host_style {
                b = b.enable_virtual_host_style();
            }
            Operator::new(b)?.finish()
        }
        BackendConfig::Gdrive { .. } => {
            let c = oauth_client(cfg, s, client)?;
            let b = services::Gdrive::default()
                .root(&root)
                .refresh_token(refresh_token(s)?)
                .client_id(&c.client_id)
                .client_secret(client_secret(cfg, c)?);
            Operator::new(b)?.finish()
        }
        BackendConfig::Onedrive { .. } => {
            let c = oauth_client(cfg, s, client)?;
            let mut b = services::Onedrive::default()
                .root(&root)
                .refresh_token(refresh_token(s)?)
                .client_id(&c.client_id);
            if let Some(cs) = c.client_secret.as_deref().filter(|v| !v.is_empty()) {
                b = b.client_secret(cs);
            }
            Operator::new(b)?.finish()
        }
        BackendConfig::Dropbox { .. } => {
            let c = oauth_client(cfg, s, client)?;
            let b = services::Dropbox::default()
                .root(&root)
                .refresh_token(refresh_token(s)?)
                .client_id(&c.client_id)
                .client_secret(client_secret(cfg, c)?);
            Operator::new(b)?.finish()
        }
        BackendConfig::Webdav {
            endpoint, username, ..
        } => {
            let pw = need(&s.webdav_password, || {
                StoreError::auth_required("WebDAV password is not set")
            })?;
            let b = services::Webdav::default()
                .endpoint(endpoint)
                .username(username)
                .password(pw)
                .root(&root);
            Operator::new(b)?.finish()
        }
        BackendConfig::Fs { root } => Operator::new(services::Fs::default().root(root))?.finish(),
        BackendConfig::Memory => Operator::new(services::Memory::default())?.finish(),
    };
    Ok(op)
}
