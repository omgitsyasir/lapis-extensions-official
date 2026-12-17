//! The app-message topic and which roles may use it.
//!
//! The sidecar never reads the envelope.

pub const TOPIC_FRIENDS: &str = "lapis.friends";

/// A topic and the roles that may deliver to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Registration {
    pub topic: &'static str,
    pub roles: &'static [&'static str],
}

/// What the sidecar registers at startup and after every reconnect.
pub const REGISTRATIONS: [Registration; 1] = [Registration {
    topic: TOPIC_FRIENDS,
    roles: &["restricted", "full", "admin"],
}];

/// `^[a-z0-9][a-z0-9.-]{0,63}$`, the lapis-p2p topic pattern.
pub fn is_valid_topic(topic: &str) -> bool {
    let b = topic.as_bytes();
    (1..=64).contains(&b.len())
        && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit())
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'.' | b'-'))
}
