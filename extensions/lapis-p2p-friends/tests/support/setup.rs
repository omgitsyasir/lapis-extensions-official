//! What each of core's friend fixtures (`fixtures/core/sidecar/friends/`) needs around it.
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
/// `FRIENDTWO-0003` and a full peer `OWN-0004`, all with app messages.
#[derive(Clone, Copy)]
pub struct Setup {
    /// Core's placeholder ids and the fake network's ids that stand in for them.
    pub ids: &'static [(&'static str, &'static str)],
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
        ids: &[],
        app_messages: true,
        offline: &[],
        last_seen_at_ms: None,
        invite_from: None,
        incoming: &[],
        not_compared: &[],
    };
}

/// Every replayed file of `fixtures/core/sidecar/friends/`, with its setup.
pub const SETUP: &[(&str, Setup)] = &[
    (
        "errors.json",
        Setup {
            not_compared: &["/error/message"],
            ..Setup::DEFAULT
        },
    ),
    (
        "forget-peer.json",
        Setup {
            ids: &[("peer-a", "FRIEND-0002"), ("peer-b", "OWN-0004")],
            ..Setup::DEFAULT
        },
    ),
    (
        "notifications.json",
        Setup {
            ids: &[("peer-a", "ME-0001"), ("peer-b", "FRIEND-0002")],
            offline: &["OWN-0004"],
            last_seen_at_ms: Some(1_765_800_000_000),
            incoming: &[Incoming {
                from: "FRIEND-0002",
                topic: "lapis.friends",
                message: "eyJraW5kIjoiaGVsbG8ifQ==",
            }],
            ..Setup::DEFAULT
        },
    ),
    (
        "pair.json",
        Setup {
            ids: &[("peer-a", "OTHER-0005")],
            invite_from: Some("OTHER-0005"),
            not_compared: &["/result/pairing"],
            ..Setup::DEFAULT
        },
    ),
    (
        "send-own.json",
        Setup {
            ids: &[("peer-a", "FRIEND-0002")],
            ..Setup::DEFAULT
        },
    ),
    (
        "send.json",
        Setup {
            ids: &[("peer-a", "FRIEND-0002"), ("peer-b", "NOPE-0009")],
            ..Setup::DEFAULT
        },
    ),
];

/// The setup of the file `name`.
pub fn setup_of(name: &str) -> Setup {
    SETUP
        .iter()
        .find(|(n, _)| *n == name)
        .unwrap_or_else(|| panic!("{name} has no entry in SETUP"))
        .1
}
