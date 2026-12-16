//! The presence model: settings (defaults plus per-game overrides), host params, the inputs
//! the wire will fill, privacy, templates, Steam rich presence and the Discord activity.

pub mod activity;
pub mod build;
mod build_parts;
pub mod host;
pub mod input;
pub mod privacy;
pub mod redact;
pub mod settings;
pub mod settings_merge;
pub mod steam;
pub mod template;

pub use activity::{Activity, Assets, Button, Party, Timestamps};
pub use build::{browsing_library_activity, build, NoPlan, PresencePlan};
pub use host::HostParams;
pub use input::{
    Achievements, Art, GameFacts, LastAchievement, Links, Localization, RunAttributes, RunParty,
    RunState,
};
pub use privacy::effective_privacy;
pub use settings::{
    ButtonKind, GameOverrides, LargeImage, NameChoice, Privacy, Rule, RuleMatch, Settings,
    SmallImage, StatusTextSource, SteamFields, Timer, UnresolvedToken,
};
