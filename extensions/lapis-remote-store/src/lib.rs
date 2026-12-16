//! Foundation of the `remote:store` Remote extension (P5-ext-01a): a cloud remote store
//! for Lapis sync on Apache OpenDAL, with client-side encryption on by default.
//!
//! Library only. The library part of P5-ext-01b's D10 change is done: drive backends take
//! their OAuth client from the host (or the user's `backend.clientId` override), nothing is
//! compiled in. The sidecar wire layer and the manifest still wait for core v0.1.0-beta.9.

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

pub use config::{BackendConfig, EncryptionMode, RemoteConfig};
pub use error::{ErrorCode, StoreError};
pub use format::KdfParams;
pub use oauth::{HostOauthClient, HostOauthClients, ResolvedClient};
pub use secrets::{KeychainSecretStore, MemorySecretStore, SecretStore};
pub use store::{Device, Limits, OpBatch, PullResult, PutOutcome, Status, StatusState, Store};

pub type Result<T> = std::result::Result<T, StoreError>;
