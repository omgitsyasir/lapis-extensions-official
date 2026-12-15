//! What can go wrong, and how the host is told. No message holds a URL, a key or file contents.

/// A failed `describe`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    BadRequest(&'static str),
    #[error("only Steam games with a numeric app id can be described")]
    UnsupportedGame,
    #[error("Steam has nothing on this game")]
    NotFound,
    #[error("Steam is limiting requests; try again later")]
    RateLimited,
    #[error("Steam could not be reached")]
    Unavailable,
    #[error("{0}")]
    BadResponse(&'static str),
    #[error("Steam's achievements for this game could not be read")]
    AchievementsUnavailable { key: Key },
}

/// What part a Web API key had in a failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// None is configured.
    Absent,
    /// Steam does not take it.
    Refused,
    /// One is configured, and Steam did not refuse it.
    NotRefused,
}

impl Error {
    /// The stable `data.code`.
    pub fn code(&self) -> &'static str {
        match self {
            Self::BadRequest(_) => "steam.bad-request",
            Self::UnsupportedGame => "steam.unsupported-game",
            Self::NotFound => "steam.not-found",
            Self::RateLimited => "steam.rate-limited",
            Self::Unavailable => "steam.unavailable",
            Self::BadResponse(_) => "steam.bad-response",
            Self::AchievementsUnavailable { .. } => "steam.achievements-unavailable",
        }
    }

    /// Whether trying again can help.
    pub fn retryable(&self) -> bool {
        matches!(self, Self::RateLimited | Self::Unavailable)
    }

    /// What the player can do about it.
    pub fn action(&self) -> Option<&'static str> {
        match self {
            Self::AchievementsUnavailable { key: Key::Absent } => {
                Some("Add a Steam Web API key (webApiKey) in this extension's settings.")
            }
            Self::AchievementsUnavailable { key: Key::Refused } => {
                Some("Check the Steam Web API key (webApiKey) in this extension's settings.")
            }
            _ => None,
        }
    }
}
