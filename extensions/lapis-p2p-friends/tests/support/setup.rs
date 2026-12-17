//! What each provisional friend fixture needs around it, kept out of the files so that they
//! have core's shape (only the exchange). Core is pinned at beta.11, which publishes none; when
//! it publishes friend fixtures (P9-core-03), copy them, re-key this table by their names, and
//! delete `fixtures/p2p-friends/`.
#![allow(dead_code)]

/// A message waiting for the sidecar at start (sent by `from` on `topic`).
pub struct Incoming {
    pub from: &'static str,
    pub topic: &'static str,
    /// Padded base64 of the message bytes.
    pub message: &'static str,
}

/// The fake network of one fixture. Anything not named is the default world: this device
/// `ME-0001`, a restricted friend `FRIEND-0002` that is online and listening, a stranger
/// `FRIENDTWO-0003` and an own device `OWN-0004`, all with app messages.
#[derive(Clone, Copy)]
pub struct Setup {
    pub app_messages: bool,
    /// Devices that are offline.
    pub offline: &'static [&'static str],
    pub last_seen_at_ms: Option<u64>,
    /// A device that has started a pairing: its text replaces `params.pairing` of every
    /// `friend.pairAccept` the file sends.
    pub invite_from: Option<&'static str>,
    pub incoming: &'static [Incoming],
    /// JSON pointers (into an `expect` message) of fields that vary and are not compared; the
    /// member must still be there.
    pub not_compared: &'static [&'static str],
}

impl Setup {
    pub const DEFAULT: Setup = Setup {
        app_messages: true,
        offline: &[],
        last_seen_at_ms: None,
        invite_from: None,
        incoming: &[],
        not_compared: &[],
    };
}

// The `peer-seen-*` files show the own device alone: the friend is offline there, since every
// connected peer is reported.
const OWN_OFFLINE: Setup = Setup {
    offline: &["OWN-0004", "FRIEND-0002"],
    ..Setup::DEFAULT
};
const FRIEND_OFFLINE: Setup = Setup {
    offline: &["FRIEND-0002"],
    ..Setup::DEFAULT
};
const NO_APP_MESSAGES: Setup = Setup {
    app_messages: false,
    ..Setup::DEFAULT
};

/// Every file of `fixtures/p2p-friends/contract/`, with its setup.
pub const SETUP: &[(&str, Setup)] = &[
    (
        "forget-peer-bad-cause.json",
        Setup {
            not_compared: &["/error/message"],
            ..Setup::DEFAULT
        },
    ),
    ("forget-peer-block-queued.json", FRIEND_OFFLINE),
    ("forget-peer-deferred.json", FRIEND_OFFLINE),
    ("forget-peer-own.json", Setup::DEFAULT),
    ("forget-peer-restricted.json", Setup::DEFAULT),
    ("forget-peer-unknown.json", Setup::DEFAULT),
    (
        "pair-accept-rejected.json",
        Setup {
            not_compared: &["/error/message"],
            ..Setup::DEFAULT
        },
    ),
    (
        "pair-accept.json",
        Setup {
            invite_from: Some("OTHER-0005"),
            ..Setup::DEFAULT
        },
    ),
    (
        "pair-start.json",
        Setup {
            not_compared: &["/result/pairing"],
            ..Setup::DEFAULT
        },
    ),
    (
        "peer-seen-last-seen.json",
        Setup {
            last_seen_at_ms: Some(1_700_000_000_000),
            ..OWN_OFFLINE
        },
    ),
    ("peer-seen-offline.json", OWN_OFFLINE),
    ("peer-seen-online.json", FRIEND_OFFLINE),
    (
        "received.json",
        Setup {
            incoming: &[Incoming {
                from: "FRIEND-0002",
                topic: "lapis.friends",
                message: "aGVsbG8=",
            }],
            ..Setup::DEFAULT
        },
    ),
    ("send-all-of-mixed.json", Setup::DEFAULT),
    (
        "send-app-messages-missing-unreachable.json",
        NO_APP_MESSAGES,
    ),
    ("send-delivered.json", Setup::DEFAULT),
    ("send-offline-without-ttl-unreachable.json", FRIEND_OFFLINE),
    ("send-own-scope-to-friend-unreachable.json", Setup::DEFAULT),
    ("send-queued-with-ttl.json", FRIEND_OFFLINE),
    (
        "status-app-messages-missing.json",
        Setup {
            not_compared: &["/result/problem/message"],
            ..NO_APP_MESSAGES
        },
    ),
    ("status-ok.json", Setup::DEFAULT),
    ("transport-ids.json", Setup::DEFAULT),
];

/// The setup of the file `name`.
pub fn setup_of(name: &str) -> Setup {
    SETUP
        .iter()
        .find(|(n, _)| *n == name)
        .unwrap_or_else(|| panic!("{name} has no entry in SETUP"))
        .1
}
