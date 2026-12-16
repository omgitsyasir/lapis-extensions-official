//! From settings, host params and run inputs to the Discord activity to show.

use super::activity::{text_field, Activity, Assets, Party, TYPE_PLAYING};
use super::build_parts::{
    buttons, header_fields, large_image, small_image, store_link, timestamps, with_playtime,
    ASSET_LAPIS, LAPIS_TEXT,
};
use super::host::HostParams;
use super::input::{GameFacts, Localization, RunState};
use super::privacy::effective_privacy;
use super::redact::redact;
use super::settings::{GameOverrides, Privacy, Settings, Timer};
use super::settings_merge::effective;
use super::steam;
use super::template::{render, Vars};
use crate::error::DiscordError;

/// What to show, and through which Discord application.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresencePlan {
    pub application_id: String,
    pub activity: Activity,
}

/// Why there is nothing to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoPlan {
    /// The privacy in effect is `off` (a setting, a rule or a run attribute).
    PrivacyOff,
    /// Neither a per-game nor a host Discord application id is set.
    ApplicationIdMissing,
}

impl NoPlan {
    /// The error to surface, if any: `discord.application-id-missing` for a missing id.
    pub fn error(self) -> Option<DiscordError> {
        match self {
            NoPlan::PrivacyOff => None,
            NoPlan::ApplicationIdMissing => Some(DiscordError::application_id_missing(
                "no Discord application id: set one for the game or let the host provide one",
            )),
        }
    }
}

/// The text shown when privacy is `generic`.
pub const GENERIC_DETAILS: &str = "Playing a game";
/// The details of the browsing-library presence.
pub const BROWSING_DETAILS: &str = "Browsing library";
/// The line shown during the achievement flash: `Achievement unlocked: <name>`.
pub const ACHIEVEMENT_PREFIX: &str = "Achievement unlocked: ";

/// The application id in effect: the game's own `applicationId`, else the host param
/// `applicationId` (invalid ids count as absent). At `generic` only the host's: a per-game
/// application would make Discord show the game's name.
pub fn application_id(
    game_application_id: Option<&str>,
    host: &HostParams,
    privacy: Privacy,
) -> Option<String> {
    game_application_id
        .filter(|_| privacy != Privacy::Generic)
        .filter(|id| HostParams::is_application_id(id))
        .or_else(|| host.application_id())
        .map(str::to_owned)
}

/// The presence for one run of one game, or why there is none, from the model: the defaults
/// merged with the game's overrides. A thin wrapper over [`build_effective`].
pub fn build(
    defaults: &Settings,
    overrides: Option<&GameOverrides>,
    host: &HostParams,
    facts: &GameFacts,
    run: &RunState,
    loc: &Localization,
    now_unix_ms: u64,
) -> Result<PresencePlan, NoPlan> {
    build_effective(
        &effective(defaults, overrides),
        overrides.and_then(|o| o.application_id.as_deref()),
        host,
        facts,
        run,
        loc,
        now_unix_ms,
    )
}

/// The presence for one run of one game, or why there is none, from the settings in effect
/// (e.g. [`parse_layers`](super::settings_wire::parse_layers)) and the game's own
/// `applicationId`. `now_unix_ms` is the clock.
pub fn build_effective(
    settings: &Settings,
    game_application_id: Option<&str>,
    host: &HostParams,
    facts: &GameFacts,
    run: &RunState,
    loc: &Localization,
    now_unix_ms: u64,
) -> Result<PresencePlan, NoPlan> {
    let privacy = effective_privacy(settings, facts, run);
    if privacy == Privacy::Off {
        return Err(NoPlan::PrivacyOff);
    }
    let application_id =
        application_id(game_application_id, host, privacy).ok_or(NoPlan::ApplicationIdMissing)?;
    // Everything below sees only what this privacy level may show.
    let (facts, run) = redact(privacy, facts, run);
    let (facts, run) = (&facts, &run);
    let activity = match privacy {
        Privacy::Full => full(settings, facts, run, loc, now_unix_ms),
        Privacy::GameOnly => game_only(settings, facts, run),
        Privacy::Generic | Privacy::Off => generic(settings, run),
    };
    Ok(PresencePlan {
        application_id,
        activity,
    })
}

fn title_of(facts: &GameFacts) -> Option<String> {
    let title = facts.title.trim();
    (!title.is_empty()).then(|| title.to_owned())
}

fn vars(facts: &GameFacts, run: &RunState, loc: &Localization, s: &Settings, now: u64) -> Vars {
    Vars {
        title: title_of(facts),
        status: steam::status_text(s, run, loc),
        fields: steam::fields(s, run, loc),
        achievements: facts.achievements,
        playtime_seconds: Some(facts.total_playtime_seconds),
        session_seconds: Some(now.saturating_sub(run.started_at_unix_ms) / 1000),
        platform: facts.platform.clone(),
        device: run.device.clone(),
    }
}

fn flash(settings: &Settings, run: &RunState, now: u64) -> Option<String> {
    let window_ms = u64::from(settings.achievement_flash_seconds?) * 1000;
    let last = run.last_achievement.as_ref()?;
    let age = now.checked_sub(last.unlocked_at_unix_ms)?;
    (age <= window_ms).then(|| format!("{ACHIEVEMENT_PREFIX}{}", last.name.trim()))
}

fn full(s: &Settings, facts: &GameFacts, run: &RunState, loc: &Localization, now: u64) -> Activity {
    let vars = vars(facts, run, loc, s, now);
    let line1 = render(&s.line1, &vars);
    let mut line2 = flash(s, run, now).unwrap_or_else(|| render(&s.line2, &vars));
    if s.timer == Timer::TotalPlaytime {
        line2 = with_playtime(&line2, facts.total_playtime_seconds);
    }
    let link = store_link(facts);
    let (small_image, small_text) = small_image(s, facts, run, &vars);
    let mut activity = Activity {
        kind: TYPE_PLAYING,
        details: text_field(&line1),
        state: text_field(&line2),
        timestamps: timestamps(s.timer, run),
        assets: Some(Assets {
            large_image: Some(large_image(s.large_image, &facts.art)),
            large_text: text_field(&render(&s.large_image_text, &vars)),
            large_url: link.clone().filter(|_| s.clickable_art),
            small_image,
            small_text,
            small_url: None,
        }),
        party: steam::party(run)
            .filter(|_| s.show_party)
            .map(|(size, max)| Party {
                id: None,
                size: [size, max],
            }),
        buttons: buttons(s, facts),
        ..Activity::default()
    };
    if s.clickable_title && activity.details.is_some() {
        activity.details_url = link.clone();
    }
    if s.clickable_line2 && activity.state.is_some() {
        activity.state_url = link;
    }
    header_fields(&mut activity, s, vars.title.as_deref());
    activity
}

fn game_only(s: &Settings, facts: &GameFacts, run: &RunState) -> Activity {
    let title = title_of(facts);
    let vars = Vars {
        title: title.clone(),
        ..Vars::default()
    };
    let (small_image, small_text) = small_image(s, facts, run, &vars);
    let mut activity = Activity {
        kind: TYPE_PLAYING,
        details: title.as_deref().and_then(text_field),
        timestamps: timestamps(s.timer, run),
        assets: Some(Assets {
            large_image: Some(large_image(s.large_image, &facts.art)),
            large_text: title.as_deref().and_then(text_field),
            small_image,
            small_text,
            ..Assets::default()
        }),
        ..Activity::default()
    };
    header_fields(&mut activity, s, title.as_deref());
    activity
}

fn lapis_assets() -> Option<Assets> {
    Some(Assets {
        large_image: Some(ASSET_LAPIS.to_owned()),
        large_text: Some(LAPIS_TEXT.to_owned()),
        ..Assets::default()
    })
}

fn generic(s: &Settings, run: &RunState) -> Activity {
    let mut activity = Activity {
        kind: TYPE_PLAYING,
        details: Some(GENERIC_DETAILS.to_owned()),
        timestamps: timestamps(s.timer, run),
        assets: lapis_assets(),
        ..Activity::default()
    };
    header_fields(&mut activity, s, None);
    activity
}

/// The "Browsing library" presence (shown while the launcher window is visible and nothing
/// runs; the service applies those gates and the input-idle check); `None` unless
/// `browsing` is on (it is off by default; defaults only) and presence is enabled.
pub fn browsing_library_activity(settings: &Settings) -> Option<Activity> {
    (settings.enabled && settings.browsing_library && settings.privacy != Privacy::Off).then(|| {
        Activity {
            kind: TYPE_PLAYING,
            details: Some(BROWSING_DETAILS.to_owned()),
            assets: lapis_assets(),
            ..Activity::default()
        }
    })
}
