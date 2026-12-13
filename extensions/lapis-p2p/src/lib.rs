//! Sidecar for the `acquisition:p2p` capability: serves one `acquire` by driving the
//! host-supervised lapis-p2p daemon over its control socket.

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
