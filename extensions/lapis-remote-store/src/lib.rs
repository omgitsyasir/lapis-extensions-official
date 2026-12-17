//! The `remote:store` Remote extension: a cloud remote store for Lapis sync on Apache
//! OpenDAL, with client-side encryption on by default. The library (P5-ext-01a) and the
//! sidecar wire of protocol v1 on core v0.1.0-beta.11 ([`wire`], served by the
//! `lapis-remote-store` binary; P5-ext-01b). Drive backends take their OAuth client from the
//! host (or the user's `clientId` override); nothing is compiled in.

#![cfg_attr(
    not(test),
    deny(clippy::print_stdout, clippy::unwrap_used, clippy::expect_used)
)]

pub mod backend;
pub mod config;
pub mod crypto;
pub mod cursor;
pub mod error;
pub mod format;
pub mod layout;
mod localfs;
pub mod oauth;
pub mod secrets;
pub mod store;
pub mod wire;

pub use config::{BackendConfig, EncryptionMode, RemoteConfig};
pub use error::{ErrorCode, StoreError};
pub use format::KdfParams;
pub use oauth::{HostOauthClient, HostOauthClients, ResolvedClient};
pub use secrets::{KeychainSecretStore, MemorySecretStore, SecretStore};
pub use store::{Device, Limits, OpBatch, PullResult, PutOutcome, Status, StatusState, Store};
pub use wire::{serve, Deps};

pub type Result<T> = std::result::Result<T, StoreError>;
