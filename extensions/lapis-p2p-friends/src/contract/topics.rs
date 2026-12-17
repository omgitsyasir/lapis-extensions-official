//! The two app-message topics and which roles may use them.
//!
//! The own-device topic is for the user's own devices (role `full` or `admin`); friends use
//! the other one. The sidecar never reads the envelope: core names the scope of each send and
//! the topic follows it.

use super::send::Scope;

pub const TOPIC_FRIENDS: &str = "lapis.friends";
pub const TOPIC_OWN: &str = "lapis.friends.own";

/// A topic and the roles that may deliver to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Registration {
    pub topic: &'static str,
    pub roles: &'static [&'static str],
}

/// What the sidecar registers at startup and after every reconnect.
pub const REGISTRATIONS: [Registration; 2] = [
    Registration {
        topic: TOPIC_FRIENDS,
        roles: &["restricted", "full", "admin"],
    },
    Registration {
        topic: TOPIC_OWN,
        roles: &["full", "admin"],
    },
];

/// The topic a message of this scope goes on, whatever the peer's role.
pub fn topic_for_scope(scope: Scope) -> &'static str {
    match scope {
        Scope::Own => TOPIC_OWN,
        Scope::Friend => TOPIC_FRIENDS,
    }
}

/// `^[a-z0-9][a-z0-9.-]{0,63}$`, the lapis-p2p topic pattern.
pub fn is_valid_topic(topic: &str) -> bool {
    let b = topic.as_bytes();
    (1..=64).contains(&b.len())
        && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit())
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'.' | b'-'))
}
