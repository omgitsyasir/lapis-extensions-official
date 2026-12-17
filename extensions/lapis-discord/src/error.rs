//! `discord.*` error codes and the error type every operation returns.
//!
//! Codes are kebab-case because the sidecar protocol requires `data.code` to match
//! `^[a-z0-9][a-z0-9._-]{0,63}$`. Keep every other dotted string out of this file:
//! `just docs-check` reads its string literals as error codes.

/// Longest message kept from Discord or an I/O error.
const MAX_MESSAGE: usize = 2048;

/// What went wrong, as a stable machine-readable code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorCode {
    NotRunning,
    Handshake,
    Protocol,
    Closed,
    Rejected,
    InvalidSetting,
    ApplicationIdMissing,
    Io,
    LibraryMissing,
}

impl ErrorCode {
    /// Every code, in documentation order.
    pub const ALL: [ErrorCode; 9] = [
        ErrorCode::NotRunning,
        ErrorCode::Handshake,
        ErrorCode::Protocol,
        ErrorCode::Closed,
        ErrorCode::Rejected,
        ErrorCode::InvalidSetting,
        ErrorCode::ApplicationIdMissing,
        ErrorCode::Io,
        ErrorCode::LibraryMissing,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            ErrorCode::NotRunning => "discord.not-running",
            ErrorCode::Handshake => "discord.handshake",
            ErrorCode::Protocol => "discord.protocol",
            ErrorCode::Closed => "discord.closed",
            ErrorCode::Rejected => "discord.rejected",
            ErrorCode::InvalidSetting => "discord.invalid-setting",
            ErrorCode::ApplicationIdMissing => "discord.application-id-missing",
            ErrorCode::Io => "discord.io",
            ErrorCode::LibraryMissing => "discord.library-missing",
        }
    }

    /// Whether the same call may succeed later without user action (Discord starting or
    /// restarting).
    pub fn retryable(self) -> bool {
        matches!(
            self,
            ErrorCode::NotRunning | ErrorCode::Closed | ErrorCode::Io
        )
    }
}

/// An error with a code and a human-readable message (never containing secrets).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{}: {message}", code.as_str())]
pub struct DiscordError {
    pub code: ErrorCode,
    pub message: String,
}

macro_rules! constructors {
    ($($name:ident => $code:ident),* $(,)?) => {
        $(
            pub fn $name(message: impl Into<String>) -> Self {
                Self::new(ErrorCode::$code, message)
            }
        )*
    };
}

impl DiscordError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        let mut message = message.into();
        if message.len() > MAX_MESSAGE {
            let mut end = MAX_MESSAGE;
            while !message.is_char_boundary(end) {
                end -= 1;
            }
            message.truncate(end);
        }
        Self { code, message }
    }

    constructors! {
        not_running => NotRunning,
        handshake => Handshake,
        protocol => Protocol,
        closed => Closed,
        rejected => Rejected,
        invalid_setting => InvalidSetting,
        application_id_missing => ApplicationIdMissing,
        io => Io,
        library_missing => LibraryMissing,
    }
}

impl From<std::io::Error> for DiscordError {
    fn from(err: std::io::Error) -> Self {
        DiscordError::io(err.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn protocol_shaped(code: &str) -> bool {
        let bytes = code.as_bytes();
        (1..=64).contains(&bytes.len())
            && (bytes[0].is_ascii_lowercase() || bytes[0].is_ascii_digit())
            && bytes.iter().all(|b| {
                b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'-')
            })
    }

    #[test]
    fn codes_match_the_protocol_pattern_and_are_unique() {
        let mut seen = std::collections::HashSet::new();
        for code in ErrorCode::ALL {
            let text = code.as_str();
            assert!(protocol_shaped(text), "{text}");
            assert!(text.starts_with("discord."), "{text}");
            assert!(seen.insert(text), "duplicate {text}");
        }
    }

    #[test]
    fn retryable_codes() {
        let retryable: Vec<_> = ErrorCode::ALL
            .into_iter()
            .filter(|c| c.retryable())
            .collect();
        assert_eq!(
            retryable,
            [ErrorCode::NotRunning, ErrorCode::Closed, ErrorCode::Io]
        );
    }

    #[test]
    fn display_and_truncation() {
        let err = DiscordError::rejected("bad activity");
        assert_eq!(err.to_string(), "discord.rejected: bad activity");
        let long = DiscordError::protocol("é".repeat(MAX_MESSAGE));
        assert!(long.message.len() <= MAX_MESSAGE);
    }
}
