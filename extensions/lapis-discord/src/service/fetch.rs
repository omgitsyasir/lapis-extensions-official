//! Fetching from the engine: at most one `getGame` in flight per game (a trigger meanwhile
//! runs it once more after), `getPresenceText` once the game is known, retries after 15 s,
//! 60 s and 300 s, and the library-missing state (set by `-32601`, not retried, cleared by the
//! next successful call). Results come back to the driver as [`Input::GameFetched`] and
//! [`Input::TextFetched`].

use std::time::Duration;

use super::driver::{Driver, Input, Timer};
use super::mapping::localization_from;
use super::{EngineApi, EngineError};
use crate::contract::game::GameDto;
use crate::contract::presence_text::PresenceTextDto;

/// When a failed `getGame` (of a game without facts yet) is tried again.
pub const GET_GAME_RETRY: [Duration; 3] = [
    Duration::from_secs(15),
    Duration::from_secs(60),
    Duration::from_secs(300),
];
/// When a `getPresenceText` that gave nothing (`null`, an error, a timeout) is tried again.
pub const TEXT_RETRY: [Duration; 3] = GET_GAME_RETRY;

/// A short name for an error, for the log (no values).
fn kind(err: &EngineError) -> String {
    match err {
        EngineError::LibraryMissing => "library-missing".to_owned(),
        EngineError::NotFound => "not-found".to_owned(),
        EngineError::RateLimited => "rate-limited".to_owned(),
        EngineError::Timeout => "timeout".to_owned(),
        EngineError::Other(code) => code.clone(),
        EngineError::Closed => "closed".to_owned(),
    }
}

impl<E: EngineApi> Driver<E> {
    /// Asks for the game record, unless one request is in flight (then once more after it).
    pub(crate) fn request_game(&mut self, game_id: &str) {
        let Some(entry) = self.state.games.get_mut(game_id) else {
            return;
        };
        if entry.in_flight {
            entry.dirty = true;
            return;
        }
        entry.in_flight = true;
        entry.get_game_waiting = false;
        let generation = entry.generation;
        let (engine, tx, game_id) = (self.engine.clone(), self.tx.clone(), game_id.to_owned());
        tokio::spawn(async move {
            let result = engine.get_game(&game_id).await.map(Box::new);
            let _ = tx.send(Input::GameFetched {
                game_id,
                generation,
                result,
            });
        });
    }

    /// Asks for the presence text in the host language, once the game is known and unless it
    /// is known, in flight or waiting for a retry.
    pub(crate) fn request_text(&mut self, game_id: &str) {
        let language = self.state.host.language_or_default().to_owned();
        let Some(entry) = self.state.games.get_mut(game_id) else {
            return;
        };
        let busy = entry.texts.contains_key(&language)
            || entry.text_in_flight.contains(&language)
            || entry.text_waiting.contains(&language);
        if entry.facts.is_none() || busy {
            return;
        }
        entry.text_in_flight.insert(language.clone());
        let generation = entry.generation;
        let (engine, tx, game_id) = (self.engine.clone(), self.tx.clone(), game_id.to_owned());
        tokio::spawn(async move {
            let result = engine.get_presence_text(&game_id, &language).await;
            let _ = tx.send(Input::TextFetched {
                game_id,
                generation,
                language,
                result,
            });
        });
    }

    fn set_library_missing(&mut self) {
        if !self.state.library_missing {
            self.state.library_missing = true;
            (self.log)("the engine does not offer getGame (-32601): not retried");
        }
    }

    /// A successful `getGame` or `getPresenceText` (`null` included) clears library-missing.
    fn clear_library_missing(&mut self) {
        if self.state.library_missing {
            self.state.library_missing = false;
            (self.log)("the engine answered again: library-missing cleared");
        }
    }

    pub(crate) fn on_game_fetched(
        &mut self,
        game_id: String,
        generation: u64,
        result: Result<Box<GameDto>, EngineError>,
    ) {
        if result.is_ok() {
            self.clear_library_missing();
        }
        let Some(entry) = self
            .state
            .games
            .get_mut(&game_id)
            .filter(|e| e.generation == generation)
        else {
            return;
        };
        entry.in_flight = false;
        let dirty = std::mem::take(&mut entry.dirty);
        match result {
            Ok(dto) => {
                self.state.set_game(&game_id, *dto);
                self.request_text(&game_id);
            }
            Err(EngineError::NotFound) => {
                entry.not_found = true;
                (self.log)(&format!("getGame {game_id}: not found"));
            }
            Err(EngineError::LibraryMissing) => {
                self.set_library_missing();
                return;
            }
            Err(EngineError::Closed) => return,
            Err(err) => {
                (self.log)(&format!("getGame {game_id} failed: {}", kind(&err)));
                let tries = usize::from(entry.get_game_retries);
                if entry.facts.is_none() && tries < GET_GAME_RETRY.len() {
                    entry.get_game_retries += 1;
                    entry.get_game_waiting = true;
                    let timer = Timer::GameRetry {
                        game_id: game_id.clone(),
                        generation,
                    };
                    self.schedule(GET_GAME_RETRY[tries], timer);
                }
            }
        }
        if dirty {
            self.request_game(&game_id);
        }
    }

    pub(crate) fn on_text_fetched(
        &mut self,
        game_id: String,
        generation: u64,
        language: String,
        result: Result<Option<PresenceTextDto>, EngineError>,
    ) {
        if result.is_ok() {
            self.clear_library_missing();
        }
        let Some(entry) = self
            .state
            .games
            .get_mut(&game_id)
            .filter(|e| e.generation == generation)
        else {
            return;
        };
        entry.text_in_flight.remove(&language);
        match result {
            // Another format is ignored: kept as an empty table, not asked again.
            Ok(Some(dto)) => {
                let loc = localization_from(Some(&dto)).unwrap_or_default();
                entry.texts.insert(language, loc);
            }
            Err(EngineError::LibraryMissing) => self.set_library_missing(),
            Err(EngineError::Closed | EngineError::NotFound) => {}
            Ok(None) | Err(_) => {
                let tries = entry.text_retries.entry(language.clone()).or_insert(0);
                let index = usize::from(*tries);
                if index < TEXT_RETRY.len() {
                    *tries += 1;
                    entry.text_waiting.insert(language.clone());
                    let timer = Timer::TextRetry {
                        game_id,
                        generation,
                        language,
                    };
                    self.schedule(TEXT_RETRY[index], timer);
                }
            }
        }
    }

    /// A retry whose time came; stale ones (the game ended, another language) do nothing.
    pub(crate) fn fire(&mut self, timer: Timer) {
        match timer {
            Timer::GameRetry {
                game_id,
                generation,
            } => {
                let waiting = match self.state.games.get_mut(&game_id) {
                    Some(e) if e.generation == generation => {
                        std::mem::take(&mut e.get_game_waiting)
                    }
                    _ => false,
                };
                if waiting {
                    self.request_game(&game_id);
                }
            }
            Timer::TextRetry {
                game_id,
                generation,
                language,
            } => {
                let Some(entry) = self
                    .state
                    .games
                    .get_mut(&game_id)
                    .filter(|e| e.generation == generation)
                else {
                    return;
                };
                entry.text_waiting.remove(&language);
                if language == self.state.host.language_or_default() {
                    self.request_text(&game_id);
                }
            }
        }
    }
}
