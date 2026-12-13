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
    #[error("Steam's achievements for this game could not be read without a Web API key")]
    AchievementsUnavailable,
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
            Self::AchievementsUnavailable => "steam.achievements-unavailable",
        }
    }

    /// Whether trying again can help.
    pub fn retryable(&self) -> bool {
        matches!(self, Self::RateLimited | Self::Unavailable)
    }

    /// What the player can do about it.
    pub fn action(&self) -> Option<&'static str> {
        match self {
            Self::AchievementsUnavailable => Some(
                "Add a Steam Web API key as \"webApiKey\" in config.json in this extension's data folder.",
            ),
            _ => None,
        }
    }
}
