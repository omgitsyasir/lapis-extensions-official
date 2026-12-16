//! `lapis-discord`: Discord Rich Presence for Lapis (P8-ext-01, ROADMAP D11).
//!
//! Library only until core v0.1.0-beta.10 delivers the `Service` contract (per-game
//! settings, run events, run attributes, host params): there is no sidecar wire, manifest,
//! binary or package yet. The crate holds:
//!
//! - [`ipc`]: the Discord IPC client (Windows named pipe, Unix socket), with a supervisor that
//!   reconnects when Discord starts later and re-sends the current presence.
//! - [`presence`]: the settings model (defaults for all games plus per-game overrides of every
//!   P8 option), privacy levels, templates, Steam rich-presence text and the mapping to a
//!   Discord activity.
//!
//! The stored settings are the launcher's `DiscordSettings` keys, in the extension config (the
//! defaults) and per game, described by `config.schema.json` and `game-settings.schema.json`
//! at the crate root and read by [`parse_layers`].
//!
//! Only the device actually playing posts: the wire layer will act only on run events of this
//! device. No Discord application id is compiled in; it comes from the game's own
//! `applicationId` or from the host param `applicationId` (`HostParams`).

#![cfg_attr(
    not(test),
    deny(clippy::print_stdout, clippy::unwrap_used, clippy::expect_used)
)]

pub mod error;
pub mod ipc;
pub mod presence;

pub use error::{DiscordError, ErrorCode};
pub use ipc::{Connector, IpcClient, LinkState, RealConnector, Supervisor};
pub use presence::{
    build, build_effective, parse_layers, Activity, EffectiveSettings, GameFacts, GameOverrides,
    HostParams, Localization, NoPlan, PresencePlan, Privacy, RunState, Settings,
};

pub type Result<T> = std::result::Result<T, DiscordError>;
