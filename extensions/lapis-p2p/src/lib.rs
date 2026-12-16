//! Sidecar for the `acquisition:p2p` capability: serves one `acquire` by driving the
//! host-supervised lapis-p2p daemon over its control socket.
//!
//! The crate also holds the device-group Remote library ([`group`], P5-ext-02a/02b): op log
//! and blob sync across the user's own devices. It is used by the `lapis-p2p-sync` package
//! (P5-ext-02b), which has the Remote wire; this crate has no wire layer for it.

#![cfg_attr(
    not(test),
    deny(clippy::print_stdout, clippy::unwrap_used, clippy::expect_used)
)]

pub mod acquire;
pub mod actions;
pub mod card;
pub mod clock;
pub mod daemon;
pub mod error;
pub mod failure;
pub mod finalize;
pub mod group;
pub mod paths;
pub mod progress;
pub mod session;
pub mod share;
pub mod state;
pub mod wire;

pub use acquire::run;
pub use clock::{Clock, SystemClock, Timing};
pub use daemon::SystemConnector;
pub use session::Input;
