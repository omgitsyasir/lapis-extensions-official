//! The requests this service sends to the engine, and how the engine's errors read.

use serde_json::{json, Value};

use crate::service::EngineError;
use crate::wire::{METHOD_NOT_FOUND, SERVER_ERROR};

/// `getGame {gameId}`: the game record and this extension's settings for it.
pub const GET_GAME: &str = "getGame";
/// `getPresenceText {gameId, language}`: the rich-presence localization table, or `null`.
pub const GET_PRESENCE_TEXT: &str = "getPresenceText";

/// The engine's `data.code` for an unknown game.
pub const GAME_NOT_FOUND: &str = "game.notFound";
/// The engine's `data.code` when this service sent more than 20 requests a second.
pub const RATE_LIMITED: &str = "extension.rateLimited";

pub fn get_game_params(game_id: &str) -> Value {
    json!({ "gameId": game_id })
}

pub fn get_presence_text_params(game_id: &str, language: &str) -> Value {
    json!({ "gameId": game_id, "language": language })
}

/// The meaning of an error answer: `-32601` is a core without the `library` permission or
/// without these calls; `-32000` carries the engine's code in `data.code`.
pub fn classify(code: i64, data_code: Option<&str>) -> EngineError {
    match (code, data_code) {
        (METHOD_NOT_FOUND, _) => EngineError::LibraryMissing,
        (SERVER_ERROR, Some(GAME_NOT_FOUND)) => EngineError::NotFound,
        (_, Some(RATE_LIMITED)) => EngineError::RateLimited,
        (_, Some(other)) => EngineError::Other(other.to_owned()),
        (code, None) => EngineError::Other(code.to_string()),
    }
}
