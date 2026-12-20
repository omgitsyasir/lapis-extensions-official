//! The driver: one task that owns the state and the Discord [`Supervisor`]. Its inputs are
//! events, host params, fetch results, timers, probe samples and link changes; after each it
//! renders and calls [`Supervisor::set`] only when the plan changed. When a presence starts
//! reading focus or idle time, the first update waits for the first probe reading (at most
//! [`focus::PROBE_TIMEOUT`]), so a presence that should be hidden is never shown first.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Map, Value};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tokio::time::Instant;

use super::render::render;
use super::state::State;
use super::{Clock, DetectFn, EngineApi, EngineError, LogFn, Status};
use crate::contract::events::ServiceEvent;
use crate::contract::game::GameDto;
use crate::contract::presence_text::PresenceTextDto;
use crate::focus::{self, FocusProbe, Sample};
use crate::ipc::{Connector, Issue, LinkState, Supervisor};
use crate::presence::{HostParams, PresencePlan};

/// How often a shown run is rendered again (playtime text).
pub const RERENDER: Duration = Duration::from_secs(60);
/// How long the shutdown waits for Discord to clear the activity (core allows 10 s).
pub const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(5);

/// One input of the driver.
#[derive(Debug)]
pub enum Input {
    HostParams(HostParams),
    Event(ServiceEvent),
    GameFetched {
        game_id: String,
        generation: u64,
        result: Result<Box<GameDto>, EngineError>,
    },
    TextFetched {
        game_id: String,
        generation: u64,
        language: String,
        result: Result<Option<PresenceTextDto>, EngineError>,
    },
    Probe(Sample),
    Shutdown,
}

/// A retry waiting for its time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Timer {
    GameRetry {
        game_id: String,
        generation: u64,
    },
    TextRetry {
        game_id: String,
        generation: u64,
        language: String,
    },
}

/// What the driver needs from the outside world.
pub struct DriverDeps<C: Connector> {
    pub connector: C,
    /// The process Discord attributes the activity to.
    pub pid: u32,
    pub probe: Arc<dyn FocusProbe>,
    pub clock: Arc<dyn Clock>,
    pub log: LogFn,
    pub detect_discord: DetectFn,
    /// The extension config file (the defaults layer).
    pub config: Map<String, Value>,
}

/// The running driver.
pub struct DriverHandle {
    pub input: mpsc::UnboundedSender<Input>,
    pub status: watch::Receiver<Status>,
    pub task: JoinHandle<()>,
}

pub(crate) struct Driver<E> {
    pub(crate) state: State,
    pub(crate) engine: Arc<E>,
    pub(crate) tx: mpsc::UnboundedSender<Input>,
    pub(crate) log: LogFn,
    detect_discord: DetectFn,
    clock: Arc<dyn Clock>,
    probe: Arc<dyn FocusProbe>,
    supervisor: Supervisor,
    link: LinkState,
    issue: Option<Issue>,
    last_plan: Option<Option<PresencePlan>>,
    status: watch::Sender<Status>,
    timers: BTreeMap<(Instant, u64), Timer>,
    timer_seq: u64,
    sample: Sample,
    /// The probe is being polled (a setting of the selected run needs it).
    probing: bool,
    /// Probing just turned on: Discord is not updated until the first reading arrives.
    awaiting_sample: bool,
    next_probe: Option<Instant>,
    next_render: Option<Instant>,
}

/// Starts the driver (and its Discord supervisor) on the current runtime.
pub fn spawn<C: Connector, E: EngineApi>(
    deps: DriverDeps<C>,
    engine: Arc<E>,
    host: HostParams,
) -> DriverHandle {
    let (tx, rx) = mpsc::unbounded_channel();
    let (status_tx, status) = watch::channel(Status::default());
    let driver = Driver {
        state: State::new(deps.config, host),
        engine,
        tx: tx.clone(),
        log: deps.log,
        detect_discord: deps.detect_discord,
        clock: deps.clock,
        probe: deps.probe,
        supervisor: Supervisor::spawn(deps.connector, deps.pid),
        link: LinkState::Disconnected,
        issue: None,
        last_plan: None,
        status: status_tx,
        timers: BTreeMap::new(),
        timer_seq: 0,
        sample: Sample::default(),
        probing: false,
        awaiting_sample: false,
        next_probe: None,
        next_render: None,
    };
    let task = tokio::spawn(driver.run(rx));
    DriverHandle {
        input: tx,
        status,
        task,
    }
}

impl<E: EngineApi> Driver<E> {
    async fn run(mut self, mut rx: mpsc::UnboundedReceiver<Input>) {
        let mut link = self.supervisor.state();
        let mut link_open = true;
        let mut issue = self.supervisor.issue();
        let mut issue_open = true;
        self.refresh();
        loop {
            let wake = self.next_wake();
            let far = Instant::now() + Duration::from_secs(24 * 3600);
            tokio::select! {
                input = rx.recv() => match input {
                    None | Some(Input::Shutdown) => break,
                    Some(input) => self.handle(input),
                },
                changed = link.changed(), if link_open => match changed {
                    Ok(()) => self.link = link.borrow_and_update().clone(),
                    Err(_) => link_open = false,
                },
                changed = issue.changed(), if issue_open => match changed {
                    Ok(()) => self.issue = issue.borrow_and_update().clone(),
                    Err(_) => issue_open = false,
                },
                () = tokio::time::sleep_until(wake.unwrap_or(far)), if wake.is_some() => {
                    self.fire_due();
                }
            }
            self.refresh();
        }
        let _ = tokio::time::timeout(SHUTDOWN_TIMEOUT, self.supervisor.shutdown()).await;
    }

    fn handle(&mut self, input: Input) {
        match input {
            Input::HostParams(host) => {
                let old = self.state.host.language_or_default().to_owned();
                self.state.host = host;
                if self.state.host.language_or_default() != old {
                    self.state.invalid_language = None;
                    for game_id in self.state.live_games() {
                        self.request_text(&game_id);
                    }
                }
            }
            Input::Event(event) => {
                let effects = self.state.apply(event);
                if let Some(count) = effects.dropped {
                    (self.log)(&format!(
                        "the engine dropped {count} events; reading every live game again"
                    ));
                }
                for game_id in effects.fetch {
                    self.request_game(&game_id);
                }
            }
            Input::GameFetched {
                game_id,
                generation,
                result,
            } => self.on_game_fetched(game_id, generation, result),
            Input::TextFetched {
                game_id,
                generation,
                language,
                result,
            } => self.on_text_fetched(game_id, generation, language, result),
            Input::Probe(sample) => {
                if self.probing {
                    self.sample = sample;
                    self.awaiting_sample = false;
                    self.next_probe = Some(Instant::now() + focus::POLL);
                }
            }
            Input::Shutdown => {}
        }
    }

    pub(crate) fn schedule(&mut self, after: Duration, timer: Timer) {
        self.timer_seq += 1;
        self.timers
            .insert((Instant::now() + after, self.timer_seq), timer);
    }

    fn next_wake(&self) -> Option<Instant> {
        let first_timer = self.timers.keys().next().map(|(at, _)| *at);
        [first_timer, self.next_render, self.next_probe]
            .into_iter()
            .flatten()
            .min()
    }

    fn fire_due(&mut self) {
        let now = Instant::now();
        if self.next_render.is_some_and(|at| at <= now) {
            self.next_render = None;
        }
        if self.next_probe.is_some_and(|at| at <= now) {
            self.next_probe = None;
            let (probe, tx) = (self.probe.clone(), self.tx.clone());
            tokio::spawn(async move {
                let _ = tx.send(Input::Probe(focus::sample(probe).await));
            });
        }
        while let Some(entry) = self.timers.first_entry() {
            if entry.key().0 > now {
                break;
            }
            let timer = entry.remove();
            self.fire(timer);
        }
    }

    /// Renders, sends a changed plan to Discord (unless the first probe reading is awaited),
    /// updates the status from the plan actually sent, and the timers.
    fn refresh(&mut self) {
        let now_ms = self.clock.now_unix_ms();
        let rendered = render(&self.state, now_ms, &self.sample);
        let now = Instant::now();
        if rendered.needs_probe && !self.probing {
            self.probing = true;
            self.awaiting_sample = true;
            self.next_probe = Some(now);
        } else if !rendered.needs_probe {
            self.probing = false;
            self.awaiting_sample = false;
            self.next_probe = None;
            self.sample = Sample::default();
        }
        if !self.awaiting_sample && self.last_plan.as_ref() != Some(&rendered.plan) {
            self.supervisor.set(rendered.plan.clone());
            self.last_plan = Some(rendered.plan.clone());
        }
        let detected = (self.detect_discord)();
        let connected = matches!(self.link, LinkState::Connected { .. });
        let wanted = self.last_plan.as_ref().is_some_and(Option::is_some);
        // An activity Discord refused is not showing even though the link is connected; a
        // failure is only a problem while Discord is actually present (or connected), so a
        // stopped Discord stays the plain "disconnected" state.
        let problem = rendered.problem.or_else(|| {
            (detected || connected)
                .then_some(self.issue.as_ref())
                .flatten()
                .map(|issue| crate::service::Problem::new(issue.code, issue.message.clone()))
        });
        let showing = wanted && self.issue.is_none();
        let status = Status::new(&self.link, detected, showing, problem);
        self.status.send_if_modified(|current| {
            let changed = *current != status;
            *current = status;
            changed
        });
        let flash = rendered
            .wake_at_ms
            .map(|at| now + Duration::from_millis(at.saturating_sub(now_ms)));
        let minute = rendered.run_selected.then(|| now + RERENDER);
        self.next_render = [flash, minute].into_iter().flatten().min();
    }
}
