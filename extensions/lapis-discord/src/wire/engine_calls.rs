//! The engine client: `getGame` and `getPresenceText` with our own string ids (`d1`, `d2`,
//! ...), at most 20 a second, each answered or given up after 15 s. `extension.rateLimited`
//! is retried after 1 s, at most 3 times.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use serde_json::Value;
use tokio::sync::oneshot;

use super::frame::Outbox;
use super::rate::RateGate;
use crate::contract::game::{self, GameDto};
use crate::contract::presence_text::{self, PresenceTextDto};
use crate::contract::requests;
use crate::service::{EngineApi, EngineError, LogFn};

/// How long the engine has to answer one request.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
/// The wait before a rate-limited request is sent again.
pub const RATE_LIMITED_RETRY: Duration = Duration::from_secs(1);
/// How often a rate-limited request is sent again.
pub const RATE_LIMITED_RETRIES: u32 = 3;

/// The engine's answer to one request.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Answer {
    Result(Value),
    Error {
        code: i64,
        data_code: Option<String>,
    },
}

impl Answer {
    /// The answer in a response's `result` or `error` member.
    pub(crate) fn from_members(result: Option<Value>, error: Option<Value>) -> Answer {
        match (result, error) {
            (_, Some(error)) => Answer::Error {
                code: error.get("code").and_then(Value::as_i64).unwrap_or(0),
                data_code: error
                    .pointer("/data/code")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
            },
            (Some(result), None) => Answer::Result(result),
            (None, None) => Answer::Result(Value::Null),
        }
    }
}

pub(crate) struct EngineClient {
    out: Outbox,
    log: LogFn,
    pending: Mutex<HashMap<String, oneshot::Sender<Answer>>>,
    next_id: AtomicU64,
    gate: tokio::sync::Mutex<RateGate>,
    closed: AtomicBool,
}

impl EngineClient {
    pub(crate) fn new(out: Outbox, log: LogFn) -> Self {
        Self {
            out,
            log,
            pending: Mutex::new(HashMap::new()),
            next_id: AtomicU64::new(1),
            gate: tokio::sync::Mutex::new(RateGate::default()),
            closed: AtomicBool::new(false),
        }
    }

    /// Hands a response to the request waiting for it; `false` (and one log line) for an id
    /// we never issued or already gave up on.
    pub(crate) fn route_response(&self, id: &Value, answer: Answer) -> bool {
        let waiter = id
            .as_str()
            .and_then(|id| self.pending.lock().ok()?.remove(id));
        match waiter {
            Some(tx) => {
                let _ = tx.send(answer);
                true
            }
            None => {
                (self.log)("ignored a response to an unknown request id");
                false
            }
        }
    }

    /// Stops the client: waiting requests end with [`EngineError::Closed`].
    pub(crate) fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
        if let Ok(mut pending) = self.pending.lock() {
            pending.clear();
        }
    }

    fn forget(&self, id: &str) {
        if let Ok(mut pending) = self.pending.lock() {
            pending.remove(id);
        }
    }

    async fn call_once(&self, method: &str, params: &Value) -> Result<Value, EngineError> {
        self.gate.lock().await.acquire().await;
        if self.closed.load(Ordering::SeqCst) {
            return Err(EngineError::Closed);
        }
        let id = format!("d{}", self.next_id.fetch_add(1, Ordering::SeqCst));
        let (tx, rx) = oneshot::channel();
        match self.pending.lock() {
            Ok(mut pending) => pending.insert(id.clone(), tx),
            Err(_) => return Err(EngineError::Closed),
        };
        self.out.request(&id, method, params.clone());
        match tokio::time::timeout(REQUEST_TIMEOUT, rx).await {
            Err(_) => {
                self.forget(&id);
                Err(EngineError::Timeout)
            }
            Ok(Err(_)) => Err(EngineError::Closed),
            Ok(Ok(Answer::Result(value))) => Ok(value),
            Ok(Ok(Answer::Error { code, data_code })) => {
                Err(requests::classify(code, data_code.as_deref()))
            }
        }
    }

    /// One request, sent again after 1 s while the engine answers `extension.rateLimited`.
    async fn call(&self, method: &str, params: Value) -> Result<Value, EngineError> {
        let mut retries = 0;
        loop {
            match self.call_once(method, &params).await {
                Err(EngineError::RateLimited) if retries < RATE_LIMITED_RETRIES => {
                    retries += 1;
                    tokio::time::sleep(RATE_LIMITED_RETRY).await;
                }
                other => return other,
            }
        }
    }
}

impl EngineApi for EngineClient {
    async fn get_game(&self, game_id: &str) -> Result<GameDto, EngineError> {
        let params = requests::get_game_params(game_id);
        let value = self.call(requests::GET_GAME, params).await?;
        game::parse(&value)
    }

    async fn get_presence_text(
        &self,
        game_id: &str,
        language: &str,
    ) -> Result<Option<PresenceTextDto>, EngineError> {
        let params = requests::get_presence_text_params(game_id, language);
        let value = self.call(requests::GET_PRESENCE_TEXT, params).await?;
        presence_text::parse(&value)
    }
}
