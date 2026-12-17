//! From the state to what Discord should show, and the problem to report.

use super::mapping::live_playtime;
use super::state::State;
use super::status::Problem;
use crate::focus::{self, Sample};
use crate::presence::{
    browsing_library_activity, build_effective, Localization, NoPlan, PresencePlan,
};

/// The outcome of one render.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Rendered {
    pub plan: Option<PresencePlan>,
    pub problem: Option<Problem>,
    /// A run is selected (shown, or hidden by its settings): re-render every minute.
    pub run_selected: bool,
    /// The selected run's settings read focus or idle time, or the browsing presence could
    /// show and `idleHideMinutes` is set.
    pub needs_probe: bool,
    /// Render again at this Unix millisecond (the end of an achievement flash).
    pub wake_at_ms: Option<u64>,
}

/// The browsing presence: no live run, `browsing` on, the launcher window shown, the host id
/// valid and the input-idle check (`idleHideMinutes`) not fired; unknown idle never hides.
/// Also whether the idle probe is needed (the presence could show and the setting is set).
fn browsing(state: &State, sample: &Sample) -> (Option<PresencePlan>, bool) {
    if !state.host.launcher_visible {
        return (None, false);
    }
    let Some(application_id) = state.host.application_id() else {
        return (None, false);
    };
    let settings = state.browsing_settings();
    let Some(activity) = browsing_library_activity(&settings) else {
        return (None, false);
    };
    let minutes = settings.hide_after_idle_minutes;
    let idle_fired =
        minutes.is_some_and(|m| sample.idle_seconds.is_some_and(|s| s >= u64::from(m) * 60));
    let plan = (!idle_fired).then(|| PresencePlan {
        application_id: application_id.to_owned(),
        activity,
    });
    (plan, minutes.is_some())
}

/// Renders the state at `now_ms` with the latest probe sample.
pub(crate) fn render(state: &State, now_ms: u64, sample: &Sample) -> Rendered {
    let mut out = Rendered::default();
    let mut run_problem = None;
    let selected = state.select().and_then(|run| {
        let entry = state.games.get(&run.game_id)?;
        Some((run, entry, entry.facts.as_ref()?, entry.effective.as_ref()?))
    });
    if let Some((run, entry, facts, effective)) = selected {
        let settings = &effective.settings;
        out.run_selected = true;
        out.needs_probe = focus::needs_probe(settings);
        let focused = focus::focused(sample.pid, &run.pids, run.stale_pids);
        let run_state = state.run_state(run, focused, sample.idle_seconds.unwrap_or(0));
        let mut facts = facts.clone();
        facts.total_playtime_seconds =
            live_playtime(facts.total_playtime_seconds, run.started_at_ms, now_ms);
        let empty = Localization::default();
        let loc = entry
            .texts
            .get(state.host.language_or_default())
            .unwrap_or(&empty);
        let built = build_effective(
            settings,
            effective.application_id.as_deref(),
            &state.host,
            &facts,
            &run_state,
            loc,
            now_ms,
        );
        match built {
            Ok(plan) => out.plan = Some(plan),
            Err(NoPlan::ApplicationIdMissing) => {
                run_problem = Some(Problem::application_id_missing());
            }
            Err(NoPlan::PrivacyOff) => {}
        }
        if let (Some(seconds), Some(last)) =
            (settings.achievement_flash_seconds, &run.last_achievement)
        {
            let end = last
                .unlocked_at_unix_ms
                .saturating_add(u64::from(seconds) * 1000);
            if now_ms <= end {
                out.wake_at_ms = Some(end + 1);
            }
        }
    } else if state.runs.is_empty() {
        (out.plan, out.needs_probe) = browsing(state, sample);
    }
    let host_problem = state
        .host
        .check()
        .err()
        .map(|_| Problem::invalid_host_application_id());
    out.problem = state
        .game_call_refused
        .then(Problem::library_missing)
        .or(host_problem)
        .or(run_problem);
    out
}
