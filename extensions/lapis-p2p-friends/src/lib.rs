//! `lapis-p2p-friends`: the friends transport for Lapis (P9-ext-01), contract-first.
//!
//! A `Service` sidecar whose manifest declares the permission `friends`. Core owns friend
//! records, envelopes, signatures and forwarding; this crate only moves opaque, size-capped
//! messages between core and the peers the lapis-p2p daemon knows. The agreed contract is
//! `p9-identity-friends` (lapis-program); the crate is built against it while core's friend
//! shapes and permission (not in v0.1.0-beta.11) and the lapis-p2p app channel
//! (`app.messages`) are pending.
//!
//! The crate holds:
//!
//! - [`contract`]: the only code that knows contract member names, limits, topics, the data
//!   wrapper and the transport rules.
//! - [`channel`]: the seam. [`channel::AppChannel`] (peers, topics, send, events) and
//!   [`channel::Pairing`] are small traits the service is generic over.
//! - [`daemon`]: the real channel over `lapis_p2p::daemon` (everything today's daemon offers;
//!   the app half is a gated stub until lapis-p2p ships app messages), and [`config`].
//! - [`service`]: the contract's behaviour on the seam (send, pairing, topics, transport ids,
//!   receive, peerSeen, status), free of JSON-RPC.
//! - [`error`]: the `friends.*` and `p2p.*` codes.
//! - [`wire`]: the Service protocol v1 over stdin and stdout, `serve()`.
//! - `fake` (cargo feature `fake`, tests only): an in-process network that implements both
//!   traits with the behaviour the lapis-p2p handover specifies, on virtual time.
//!
//! Nothing here reads a message: the bytes are base64 in, base64 out.

#![cfg_attr(
    not(test),
    deny(clippy::print_stdout, clippy::unwrap_used, clippy::expect_used)
)]

pub mod channel;
pub mod config;
pub mod contract;
pub mod daemon;
pub mod error;
#[cfg(feature = "fake")]
pub mod fake;
pub mod service;
pub mod wire;

pub use wire::{serve, Deps as WireDeps};
