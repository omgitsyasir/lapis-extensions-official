//! The privacy level in effect for one run.

use super::input::{GameFacts, RunState};
use super::settings::{Privacy, RuleMatch, Settings};

/// Tags that hide the presence when `hideAdult` is on (compared trimmed, ignoring case with Unicode lowercase).
pub const NSFW_TAGS: [&str; 2] = ["nsfw", "adult"];

fn has_tag(facts: &GameFacts, wanted: &str) -> bool {
    let wanted = wanted.trim().to_lowercase();
    facts.tags.iter().any(|t| t.trim().to_lowercase() == wanted)
}

/// `Off` when presence is disabled, the run is private (play privately or hidden from the
/// HUD), the game is NSFW and `hideAdult` is on, the game is known to be unfocused
/// (`run.focused == Some(false)`) and `hideUnfocused` is on, or the idle limit
/// (`idleHideMinutes`) is reached. Unknown focus (`None`) never hides. Otherwise the most
/// private of `settings.privacy` and every matching rule.
pub fn effective_privacy(settings: &Settings, facts: &GameFacts, run: &RunState) -> Privacy {
    let idle = settings
        .hide_after_idle_minutes
        .is_some_and(|minutes| run.idle_seconds >= u64::from(minutes) * 60);
    let off = !settings.enabled
        || run.attributes.play_privately
        || run.attributes.hud_hidden
        || (settings.hide_nsfw && NSFW_TAGS.iter().any(|t| has_tag(facts, t)))
        || (settings.hide_when_unfocused && run.focused == Some(false))
        || idle;
    if off {
        return Privacy::Off;
    }
    settings
        .rules
        .iter()
        .filter(|rule| match &rule.matcher {
            RuleMatch::Tag(tag) => has_tag(facts, tag),
            RuleMatch::Collection(name) => facts.collections.iter().any(|c| c == name),
        })
        .map(|rule| rule.privacy)
        .fold(settings.privacy, Ord::max)
}
