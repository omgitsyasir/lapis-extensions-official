//! `store.*` error codes and the error type every operation returns.
//!
//! Codes are kebab-case because the sidecar protocol requires `data.code` to match
//! `^[a-z0-9][a-z0-9._-]{0,63}$`. Keep every other dotted string out of this file:
//! `just docs-check` reads its string literals as error codes.

/// Longest message kept from a backend or I/O error.
const MAX_MESSAGE: usize = 2048;

/// What went wrong, as a stable machine-readable code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorCode {
    AuthRequired,
    Locked,
    NotInitialized,
    SecretStoreUnavailable,
    WrongPassphrase,
    Offline,
    NotFound,
    Integrity,
    TooLarge,
    Config,
    FormatMismatch,
    BadRequest,
    Oauth,
    OauthClientMissing,
    Io,
    Backend,
}

impl ErrorCode {
    /// Every code, in documentation order.
    pub const ALL: [ErrorCode; 16] = [
        ErrorCode::AuthRequired,
        ErrorCode::Locked,
        ErrorCode::NotInitialized,
        ErrorCode::SecretStoreUnavailable,
        ErrorCode::WrongPassphrase,
        ErrorCode::Offline,
        ErrorCode::NotFound,
        ErrorCode::Integrity,
        ErrorCode::TooLarge,
        ErrorCode::Config,
        ErrorCode::FormatMismatch,
        ErrorCode::BadRequest,
        ErrorCode::Oauth,
        ErrorCode::OauthClientMissing,
        ErrorCode::Io,
        ErrorCode::Backend,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            ErrorCode::AuthRequired => "store.auth-required",
            ErrorCode::Locked => "store.locked",
            ErrorCode::NotInitialized => "store.not-initialized",
            ErrorCode::SecretStoreUnavailable => "store.secret-store-unavailable",
            ErrorCode::WrongPassphrase => "store.wrong-passphrase",
            ErrorCode::Offline => "store.offline",
            ErrorCode::NotFound => "store.not-found",
            ErrorCode::Integrity => "store.integrity",
            ErrorCode::TooLarge => "store.too-large",
            ErrorCode::Config => "store.config",
            ErrorCode::FormatMismatch => "store.format-mismatch",
            ErrorCode::BadRequest => "store.bad-request",
            ErrorCode::Oauth => "store.oauth",
            ErrorCode::OauthClientMissing => "store.oauth-client-missing",
            ErrorCode::Io => "store.io",
            ErrorCode::Backend => "store.backend",
        }
    }

    /// Whether the same call may succeed later without user action.
    pub fn retryable(self) -> bool {
        matches!(self, ErrorCode::Offline)
    }
}

/// An error with a code and a human-readable message (never containing secrets).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{}: {message}", code.as_str())]
pub struct StoreError {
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

impl StoreError {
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
        auth_required => AuthRequired,
        locked => Locked,
        not_initialized => NotInitialized,
        secret_store_unavailable => SecretStoreUnavailable,
        wrong_passphrase => WrongPassphrase,
        offline => Offline,
        not_found => NotFound,
        integrity => Integrity,
        too_large => TooLarge,
        config => Config,
        format_mismatch => FormatMismatch,
        bad_request => BadRequest,
        oauth => Oauth,
        oauth_client_missing => OauthClientMissing,
        io => Io,
        backend => Backend,
    }
}

impl From<opendal::Error> for StoreError {
    fn from(err: opendal::Error) -> Self {
        use opendal::ErrorKind as K;
        let code = match err.kind() {
            K::NotFound => ErrorCode::NotFound,
            K::PermissionDenied => ErrorCode::AuthRequired,
            K::ConfigInvalid => ErrorCode::Config,
            K::RateLimited => ErrorCode::Offline,
            _ if err.is_temporary() => ErrorCode::Offline,
            _ => ErrorCode::Backend,
        };
        StoreError::new(code, err.to_string())
    }
}

impl From<std::io::Error> for StoreError {
    fn from(err: std::io::Error) -> Self {
        StoreError::io(err.to_string())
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
            assert!(text.starts_with("store."), "{text}");
            assert!(seen.insert(text), "duplicate {text}");
        }
    }

    #[test]
    fn only_offline_is_retryable() {
        for code in ErrorCode::ALL {
            assert_eq!(code.retryable(), code == ErrorCode::Offline, "{code:?}");
        }
    }

    #[test]
    fn display_and_truncation() {
        let err = StoreError::locked("passphrase needed");
        assert_eq!(err.to_string(), "store.locked: passphrase needed");
        let long = StoreError::backend("é".repeat(MAX_MESSAGE));
        assert!(long.message.len() <= MAX_MESSAGE);
        assert_eq!(ErrorCode::ALL.len(), 16);
        assert_eq!(
            StoreError::not_initialized("x").code.as_str(),
            "store.not-initialized"
        );
        assert_eq!(
            StoreError::secret_store_unavailable("x").code.as_str(),
            "store.secret-store-unavailable"
        );
    }

    #[test]
    fn opendal_kinds_map_to_codes() {
        let map = |k| StoreError::from(opendal::Error::new(k, "x")).code;
        assert_eq!(map(opendal::ErrorKind::NotFound), ErrorCode::NotFound);
        assert_eq!(
            map(opendal::ErrorKind::PermissionDenied),
            ErrorCode::AuthRequired
        );
        assert_eq!(map(opendal::ErrorKind::ConfigInvalid), ErrorCode::Config);
        assert_eq!(map(opendal::ErrorKind::RateLimited), ErrorCode::Offline);
        assert_eq!(map(opendal::ErrorKind::Unexpected), ErrorCode::Backend);
    }
}
