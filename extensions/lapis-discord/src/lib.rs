//! `lapis-discord`: Discord Rich Presence for Lapis (P8-ext-01, ROADMAP D11).
//!
//! A `Service` sidecar (the `lapis-discord` binary, [`serve`]) and its library. The wire
//! follows the agreed P8 contract (`p8-service-context`) and is tested against fakes until
//! core ships it (P8-core-02); the manifest and package come in part B phase 2b. The crate
//! holds:
//!
//! - [`wire`]: the protocol v1 Service wire on stdin and stdout (`initialize`, `status`,
//!   `hostParamsChanged`, `event`, `shutdown`, `statusChanged`) and the engine client
//!   (`getGame`, `getPresenceText`).
//! - [`contract`]: the only code that knows the P8-core-02 member names (event params,
//!   request and result shapes); phase 2b replays core's fixtures against it.
//! - [`service`]: run state from events, the run to show, fetching, and the driver task.
//! - [`focus`]: the foreground process and idle time (Windows, Linux X11), unknown elsewhere.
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
//! Only the device actually playing posts: the engine sends run events of this device only.
//! No Discord application id is compiled in; it comes from the game's own `applicationId` or
//! from the host param `applicationId` ([`HostParams`]).

#![cfg_attr(
    not(test),
    deny(clippy::print_stdout, clippy::unwrap_used, clippy::expect_used)
)]

pub mod contract;
pub mod error;
pub mod focus;
pub mod ipc;
pub mod presence;
pub mod service;
pub mod wire;

pub use error::{DiscordError, ErrorCode};
pub use focus::FocusProbe;
pub use ipc::{Connector, IpcClient, LinkState, RealConnector, Supervisor};
pub use presence::{
    build, build_effective, parse_layers, Activity, EffectiveSettings, GameFacts, GameOverrides,
    HostParams, Localization, NoPlan, PresencePlan, Privacy, RunState, Settings,
};
pub use service::{Clock, Status, SystemClock, TokioClock};
pub use wire::{serve, Deps};

pub type Result<T> = std::result::Result<T, DiscordError>;
