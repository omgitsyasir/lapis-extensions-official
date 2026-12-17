//! The `remote:p2p-group` Remote extension: the user's own devices as one Lapis sync remote,
//! over the lapis-p2p daemon the launcher supervises. The device group itself is
//! `lapis_p2p::group` (its [`GroupRemote`](lapis_p2p::group::GroupRemote) adapter); this crate
//! is the sidecar wire of protocol v1 on core v0.1.0-beta.11 ([`wire`], served by the
//! `lapis-p2p-sync` binary), its [`backend`] seam, the `remote.*` [`error`] codes and the
//! extension [`config`].

#![cfg_attr(
    not(test),
    deny(clippy::print_stdout, clippy::unwrap_used, clippy::expect_used)
)]

pub mod backend;
mod backend_p2p;
pub mod config;
pub mod error;
pub mod wire;

pub use backend::{Backend, Outgoing, Reply, Request};
pub use backend_p2p::P2pBackend;
pub use error::RpcError;
pub use wire::{serve, LogFn, Server};
