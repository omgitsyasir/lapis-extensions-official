//! The one place that decides which inputs a privacy level may use. [`super::build`] only
//! ever sees the redacted inputs, so a field added later cannot leak by accident.

use super::input::{GameFacts, RunState};
use super::settings::Privacy;

/// The game facts and run state a privacy level may show.
///
/// - `full`: everything.
/// - `gameOnly`: the title, art and platform; no links, Steam app id, playtime, achievements,
///   device, rich presence, party or last achievement.
/// - `generic` and `off`: only the run start (for the session timer).
pub fn redact(privacy: Privacy, facts: &GameFacts, run: &RunState) -> (GameFacts, RunState) {
    let start_only = RunState {
        started_at_unix_ms: run.started_at_unix_ms,
        ..RunState::default()
    };
    match privacy {
        Privacy::Full => (facts.clone(), run.clone()),
        Privacy::GameOnly => (
            GameFacts {
                title: facts.title.clone(),
                art: facts.art.clone(),
                platform: facts.platform.clone(),
                ..GameFacts::default()
            },
            start_only,
        ),
        Privacy::Generic | Privacy::Off => (GameFacts::default(), start_only),
    }
}
