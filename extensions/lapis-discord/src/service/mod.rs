//! The service: run state from events, game facts and presence text from the engine, the
//! choice of the run to show, and the single driver task that keeps Discord in step.
//!
//! The service layer consumes typed values ([`crate::contract`]) through [`EngineApi`]; it
//! never touches the engine's member names.

pub mod clock;
pub mod driver;
pub mod fetch;
pub mod mapping;
mod render;
pub mod state;
pub mod status;

use std::future::Future;
use std::sync::Arc;

use crate::contract::game::GameDto;
use crate::contract::presence_text::PresenceTextDto;

pub use clock::{Clock, SystemClock, TokioClock};
pub use status::{LinkKind, Problem, Status};

/// Where diagnostics go (stderr in the binary). Never given host params, settings values,
/// titles, rich-presence text or artwork URLs.
pub type LogFn = Arc<dyn Fn(&str) + Send + Sync>;

/// Checks whether a local Discord IPC endpoint is present without connecting or handshaking.
pub type DetectFn = Arc<dyn Fn() -> bool + Send + Sync>;

/// Why an engine request gave no result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineError {
    /// `-32601`: no `library` permission, or a core without these calls.
    LibraryMissing,
    /// `game.notFound`.
    NotFound,
    /// `engine.invalidLanguageTag`: the host language is not usable for presence text; not
    /// retried until the host language changes.
    InvalidLanguage,
    /// `extension.rateLimited`, still after the retries.
    RateLimited,
    /// No answer within the request timeout.
    Timeout,
    /// Any other error: the engine's `data.code`, or the JSON-RPC code as text.
    Other(String),
    /// The wire stopped.
    Closed,
}

/// The engine calls the service makes.
pub trait EngineApi: Send + Sync + 'static {
    fn get_game(&self, game_id: &str) -> impl Future<Output = Result<GameDto, EngineError>> + Send;

    fn get_presence_text(
        &self,
        game_id: &str,
        language: &str,
    ) -> impl Future<Output = Result<Option<PresenceTextDto>, EngineError>> + Send;
}
