//! What the service knows: the live runs of this device (from events), the games they belong
//! to (from `getGame` and `getPresenceText`), the host params and the config file. Pure: the
//! driver performs the fetches the [`Effects`] ask for.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde_json::{Map, Value};

use super::mapping::{attributes_from, facts_from, rich_presence_from};
use crate::contract::events::ServiceEvent;
use crate::contract::game::GameDto;
use crate::presence::{
    parse_layers, EffectiveSettings, GameFacts, HostParams, LastAchievement, Localization,
    RunState, Settings,
};

/// One live run on this device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    pub game_id: String,
    pub run_id: String,
    pub pids: BTreeSet<u32>,
    pub started_at_ms: u64,
    /// Arrival order, to break ties between equal start times.
    pub seq: u64,
    pub attributes: BTreeMap<String, String>,
    /// The fields of the latest `richPresence`, with its `status` added.
    pub rich_presence: BTreeMap<String, String>,
    pub last_achievement: Option<LastAchievement>,
    /// Set by `eventsDropped`: the pids may be stale (focus unknown) until the next
    /// `runPidsChanged`.
    pub stale_pids: bool,
}

/// One game with a live run: its record, settings and presence text, and fetch bookkeeping.
#[derive(Debug, Clone, Default)]
pub struct GameEntry {
    /// Changes when the entry is created again; results of older fetches are ignored.
    pub generation: u64,
    pub dto: Option<GameDto>,
    pub facts: Option<GameFacts>,
    pub effective: Option<EffectiveSettings>,
    pub not_found: bool,
    pub in_flight: bool,
    /// Another `getGame` trigger came while one was in flight: run it once more after.
    pub dirty: bool,
    pub get_game_retries: u8,
    pub get_game_waiting: bool,
    /// Presence text per language.
    pub texts: HashMap<String, Localization>,
    pub text_retries: HashMap<String, u8>,
    pub text_in_flight: HashSet<String>,
    pub text_waiting: HashSet<String>,
    /// Set by `gameChanged` (and `eventsDropped`): the presence text is asked for again; the
    /// old table stays in use until the new answer arrives.
    pub text_stale: bool,
}

/// What an event asks of the driver.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Effects {
    /// Games to (re)fetch with `getGame`.
    pub fetch: Vec<String>,
    /// `eventsDropped` with this count.
    pub dropped: Option<u64>,
}

/// The whole state of the service.
#[derive(Debug, Clone, Default)]
pub struct State {
    pub runs: BTreeMap<String, Run>,
    pub games: HashMap<String, GameEntry>,
    pub host: HostParams,
    /// The extension config file (the defaults layer of the settings).
    pub config: Map<String, Value>,
    /// `getGame` answered `-32601` (not retried; runs are not shown, the problem
    /// `discord.library-missing` is reported); only a successful `getGame` clears it.
    pub game_call_refused: bool,
    /// `getPresenceText` answered `-32601` (not retried; no problem, tokens use the fallback
    /// setting); cleared by a successful `getPresenceText`, or by a successful `getGame`
    /// after which the text is asked for once more.
    pub text_call_refused: bool,
    /// The language `getPresenceText` refused with `engine.invalidLanguageTag`; not asked
    /// again until the host language changes.
    pub invalid_language: Option<String>,
    next_seq: u64,
    next_generation: u64,
}

impl State {
    pub fn new(config: Map<String, Value>, host: HostParams) -> Self {
        State {
            config,
            host,
            ..State::default()
        }
    }

    fn run_mut(&mut self, run_id: &str) -> Option<&mut Run> {
        self.runs.get_mut(run_id)
    }

    /// The ids of the games with a live run, sorted.
    pub fn live_games(&self) -> Vec<String> {
        let ids: BTreeSet<&String> = self.runs.values().map(|r| &r.game_id).collect();
        ids.into_iter().cloned().collect()
    }

    fn needs_fetch(&self, game_id: &str) -> bool {
        self.games
            .get(game_id)
            .is_some_and(|g| g.facts.is_none() && !g.in_flight && !g.get_game_waiting)
    }

    fn is_live(&self, game_id: &str) -> bool {
        self.runs.values().any(|r| r.game_id == game_id)
    }

    /// Applies one event. Events naming a run that is not live are ignored.
    pub fn apply(&mut self, event: ServiceEvent) -> Effects {
        let mut fx = Effects::default();
        match event {
            ServiceEvent::RunStarted {
                game_id,
                run_id,
                pids,
                started_at_ms,
                attributes,
            } => {
                self.next_seq += 1;
                if !self.games.contains_key(&game_id) {
                    self.next_generation += 1;
                    let entry = GameEntry {
                        generation: self.next_generation,
                        ..GameEntry::default()
                    };
                    self.games.insert(game_id.clone(), entry);
                }
                let run = Run {
                    game_id: game_id.clone(),
                    run_id: run_id.clone(),
                    pids: pids.into_iter().collect(),
                    started_at_ms,
                    seq: self.next_seq,
                    attributes,
                    rich_presence: BTreeMap::new(),
                    last_achievement: None,
                    stale_pids: false,
                };
                self.runs.insert(run_id, run);
                if self.needs_fetch(&game_id) {
                    fx.fetch.push(game_id);
                }
            }
            ServiceEvent::RunPidsChanged { run_id, pids, .. } => {
                if let Some(run) = self.run_mut(&run_id) {
                    run.pids = pids.into_iter().collect();
                    run.stale_pids = false;
                }
            }
            ServiceEvent::RunEnded { run_id, .. } => {
                if let Some(run) = self.runs.remove(&run_id) {
                    if !self.is_live(&run.game_id) {
                        self.games.remove(&run.game_id);
                    }
                }
            }
            ServiceEvent::RunAttributesChanged {
                run_id, attributes, ..
            } => {
                if let Some(run) = self.run_mut(&run_id) {
                    run.attributes = attributes;
                }
            }
            ServiceEvent::RichPresence {
                run_id,
                status,
                fields,
                ..
            } => {
                if let Some(run) = self.run_mut(&run_id) {
                    run.rich_presence = rich_presence_from(&fields, status.as_deref());
                }
            }
            ServiceEvent::AchievementUnlocked {
                game_id,
                display_name,
                unlocked_at_ms,
                ..
            } => {
                let Some(name) = display_name else {
                    return fx;
                };
                for run in self.runs.values_mut().filter(|r| r.game_id == game_id) {
                    run.last_achievement = Some(LastAchievement {
                        name: name.clone(),
                        unlocked_at_unix_ms: unlocked_at_ms,
                    });
                }
            }
            ServiceEvent::GameChanged { game_id } => {
                if self.is_live(&game_id) {
                    if let Some(entry) = self.games.get_mut(&game_id) {
                        entry.text_stale = true;
                    }
                    fx.fetch.push(game_id);
                }
            }
            ServiceEvent::GameExtensionSettingsChanged { game_id } => {
                if self.is_live(&game_id) {
                    fx.fetch.push(game_id);
                }
            }
            ServiceEvent::EventsDropped { count } => {
                for run in self.runs.values_mut() {
                    run.stale_pids = true;
                }
                // A dropped gameChanged may have changed the presence text too.
                for entry in self.games.values_mut() {
                    entry.text_stale = true;
                }
                fx.fetch = self.live_games();
                fx.dropped = Some(count);
            }
        }
        fx
    }

    /// Stores a `getGame` result: facts and the settings in effect (config file, then the
    /// game's settings, key by key).
    pub fn set_game(&mut self, game_id: &str, dto: GameDto) {
        let config = &self.config;
        let Some(entry) = self.games.get_mut(game_id) else {
            return;
        };
        entry.facts = Some(facts_from(&dto));
        entry.effective = Some(parse_layers(config, &dto.settings));
        entry.not_found = false;
        entry.get_game_retries = 0;
        entry.dto = Some(dto);
    }

    /// The run to show: the live run with the greatest start time (ties: the later arrival)
    /// among runs whose game has facts and was found. While a newer run's game is still being
    /// fetched, the previous one stays the choice.
    pub fn select(&self) -> Option<&Run> {
        if self.game_call_refused {
            return None;
        }
        self.runs
            .values()
            .filter(|run| {
                self.games
                    .get(&run.game_id)
                    .is_some_and(|g| g.facts.is_some() && !g.not_found)
            })
            .max_by_key(|run| (run.started_at_ms, run.seq))
    }

    /// The run state the presence is built from. `focused` and `idle_seconds` come from the
    /// focus probe.
    pub fn run_state(&self, run: &Run, focused: Option<bool>, idle_seconds: u64) -> RunState {
        let device = self
            .games
            .get(&run.game_id)
            .and_then(|g| g.dto.as_ref())
            .and_then(|dto| dto.device_name.clone());
        RunState {
            started_at_unix_ms: run.started_at_ms,
            device,
            rich_presence: run.rich_presence.clone(),
            party: None,
            attributes: attributes_from(&run.attributes),
            focused,
            idle_seconds,
            last_achievement: run.last_achievement.clone(),
        }
    }

    /// The settings for the browsing presence: the config file over the defaults.
    pub fn browsing_settings(&self) -> Settings {
        parse_layers(&self.config, &Map::new()).settings
    }
}
