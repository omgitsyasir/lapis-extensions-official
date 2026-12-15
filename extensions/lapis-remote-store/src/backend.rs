//! Builds an OpenDAL [`Operator`] from a config and its secrets. Builders do no I/O: this
//! never connects, and nothing reads AWS environment variables or config files.

use opendal::{services, Operator};

use crate::config::BackendConfig;
use crate::secrets::{SecretStore, CLIENT_SECRET, REFRESH_TOKEN, S3_SECRET_KEY, WEBDAV_PASSWORD};
use crate::{Result, StoreError};

/// The secrets a backend may need; `Debug` shows only whether each is set.
#[derive(Default, Clone)]
pub struct BackendSecrets {
    pub s3_secret_key: Option<String>,
    pub webdav_password: Option<String>,
    pub refresh_token: Option<String>,
    pub client_secret: Option<String>,
}

impl std::fmt::Debug for BackendSecrets {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let show = |v: &Option<String>| if v.is_some() { "<set>" } else { "<unset>" };
        f.debug_struct("BackendSecrets")
            .field("s3_secret_key", &show(&self.s3_secret_key))
            .field("webdav_password", &show(&self.webdav_password))
            .field("refresh_token", &show(&self.refresh_token))
            .field("client_secret", &show(&self.client_secret))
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

fn client_secret(s: &BackendSecrets) -> Result<&str> {
    need(&s.client_secret, || {
        StoreError::config("the OAuth client secret is not set")
    })
}

/// Validates `cfg` and builds its operator (no layers).
pub fn build_operator(cfg: &BackendConfig, s: &BackendSecrets) -> Result<Operator> {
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
                StoreError::config("S3 secret key is not set")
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
        BackendConfig::Gdrive { client_id, .. } => {
            let b = services::Gdrive::default()
                .root(&root)
                .refresh_token(refresh_token(s)?)
                .client_id(client_id)
                .client_secret(client_secret(s)?);
            Operator::new(b)?.finish()
        }
        BackendConfig::Onedrive { client_id, .. } => {
            let mut b = services::Onedrive::default()
                .root(&root)
                .refresh_token(refresh_token(s)?)
                .client_id(client_id);
            if let Some(cs) = s.client_secret.as_deref().filter(|v| !v.is_empty()) {
                b = b.client_secret(cs);
            }
            Operator::new(b)?.finish()
        }
        BackendConfig::Dropbox { client_id, .. } => {
            let b = services::Dropbox::default()
                .root(&root)
                .refresh_token(refresh_token(s)?)
                .client_id(client_id)
                .client_secret(client_secret(s)?);
            Operator::new(b)?.finish()
        }
        BackendConfig::Webdav {
            endpoint, username, ..
        } => {
            let pw = need(&s.webdav_password, || {
                StoreError::config("WebDAV password is not set")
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
