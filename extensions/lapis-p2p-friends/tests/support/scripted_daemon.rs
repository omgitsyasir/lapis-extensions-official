//! A scripted `lapis_p2p::daemon::Daemon`: canned answers per method, a call log, and an
//! optional gate that holds a call on a blocking thread. No socket or pipe is ever opened.
#![allow(dead_code)]

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};

use lapis_p2p::daemon::rpc::Failure;
use lapis_p2p::daemon::{Daemon, DaemonInput, Event, RpcError};
use lapis_p2p_friends::daemon::{DaemonChannel, Opened, Opener};
use serde_json::{json, Value};

type Answer = Result<Value, RpcError>;

#[derive(Default)]
struct Inner {
    /// One-shot answers, used first.
    queued: HashMap<String, VecDeque<Answer>>,
    /// The answer once the queue is empty.
    sticky: HashMap<String, Answer>,
    log: Vec<(String, Value)>,
    gate: Option<Receiver<()>>,
    /// `error.data.reason` of the failures of a method.
    reasons: HashMap<String, String>,
    /// Told once, when the last holder of the daemon lets go of it.
    on_drop: Option<Sender<()>>,
}

impl Drop for Inner {
    fn drop(&mut self) {
        if let Some(tx) = self.on_drop.take() {
            let _ = tx.send(());
        }
    }
}

#[derive(Clone, Default)]
pub struct ScriptedDaemon {
    inner: Arc<Mutex<Inner>>,
}

impl ScriptedDaemon {
    pub fn new() -> Self {
        Self::default()
    }

    fn with<R>(&self, f: impl FnOnce(&mut Inner) -> R) -> R {
        f(&mut self.inner.lock().unwrap())
    }

    /// Always answers `method` with `result` (after the queued answers).
    pub fn answer(self, method: &str, result: Value) -> Self {
        self.with(|i| i.sticky.insert(method.to_owned(), Ok(result)));
        self
    }

    /// Always fails `method`.
    pub fn fail(self, method: &str, error: RpcError) -> Self {
        self.with(|i| i.sticky.insert(method.to_owned(), Err(error)));
        self
    }

    /// Always fails `method` with this code and `error.data.reason`.
    pub fn refuse(self, method: &str, code: i64, reason: &str) -> Self {
        self.with(|i| i.reasons.insert(method.to_owned(), reason.to_owned()));
        let message = reason.to_owned();
        self.fail(method, RpcError::Rpc { code, message })
    }

    /// The next call of `method` gets this answer, once.
    pub fn then(self, method: &str, answer: Answer) -> Self {
        self.with(|i| {
            i.queued
                .entry(method.to_owned())
                .or_default()
                .push_back(answer)
        });
        self
    }

    /// The next call (any method) waits until the returned sender is used or dropped.
    pub fn gate(&self) -> Sender<()> {
        let (tx, rx) = channel();
        self.with(|i| i.gate = Some(rx));
        tx
    }

    /// A signal that arrives when the last holder drops this daemon (an explicit channel to
    /// wait on instead of a clock). Hand the daemon over without keeping a clone.
    pub fn on_drop(&self) -> Receiver<()> {
        let (tx, rx) = channel();
        self.with(|i| i.on_drop = Some(tx));
        rx
    }

    pub fn calls(&self) -> Vec<String> {
        self.with(|i| i.log.iter().map(|(m, _)| m.clone()).collect())
    }

    pub fn params_of(&self, method: &str) -> Vec<Value> {
        self.with(|i| {
            i.log
                .iter()
                .filter(|(m, _)| m == method)
                .map(|(_, p)| p.clone())
                .collect()
        })
    }
}

impl Daemon for ScriptedDaemon {
    fn call_reasoned(&self, method: &str, params: Value) -> Result<Value, Failure> {
        self.call(method, params)
            .map_err(|e| (e, self.with(|i| i.reasons.get(method).cloned())))
    }

    fn call(&self, method: &str, params: Value) -> Answer {
        let gate = self.with(|i| i.gate.take());
        if let Some(gate) = gate {
            let _ = gate.recv(); // blocks this thread, never the async runtime
        }
        self.with(|i| {
            i.log.push((method.to_owned(), params));
            if let Some(answer) = i.queued.get_mut(method).and_then(VecDeque::pop_front) {
                return answer;
            }
            i.sticky.get(method).cloned().unwrap_or(Err(RpcError::Rpc {
                code: -32601,
                message: "method not found".to_owned(),
            }))
        })
    }
}

/// A daemon event as the events connection delivers it.
pub fn event(kind: &str, data: Value) -> DaemonInput {
    DaemonInput::Event(Event {
        kind: kind.to_owned(),
        data,
    })
}

pub fn peer_event(kind: &str, device: &str) -> DaemonInput {
    event(kind, json!({ "deviceId": device }))
}

/// One scripted connection.
pub struct Scripted {
    pub daemon: ScriptedDaemon,
    pub events: Sender<DaemonInput>,
    receiver: Receiver<DaemonInput>,
    pub local_id: String,
}

impl Scripted {
    pub fn new(daemon: ScriptedDaemon, local_id: &str) -> Self {
        let (events, receiver) = channel();
        Self {
            daemon,
            events,
            receiver,
            local_id: local_id.to_owned(),
        }
    }
}

/// An opener that hands out the given connections in order, then fails as unavailable; the
/// counter says how many opens were made.
pub fn opener(connections: Vec<Scripted>) -> (Opener, Arc<AtomicUsize>) {
    let queue = Mutex::new(connections.into_iter().collect::<VecDeque<_>>());
    let opens = Arc::new(AtomicUsize::new(0));
    let counter = opens.clone();
    let opener: Opener = Box::new(move || {
        counter.fetch_add(1, Ordering::SeqCst);
        match queue.lock().unwrap().pop_front() {
            Some(c) => Ok(Opened {
                daemon: Arc::new(c.daemon),
                events: c.receiver,
                local_id: c.local_id,
            }),
            None => Err(RpcError::Unavailable("scripted: no daemon".to_owned())),
        }
    });
    (opener, opens)
}

/// A channel over one scripted connection.
pub fn channel_over(
    daemon: &ScriptedDaemon,
    local_id: &str,
) -> (DaemonChannel, Sender<DaemonInput>) {
    let scripted = Scripted::new(daemon.clone(), local_id);
    let events = scripted.events.clone();
    let (opener, _) = opener(vec![scripted]);
    (DaemonChannel::new(opener), events)
}
