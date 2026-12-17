//! The `event` notification: params `{type, ...}`, one per run event of this device (core
//! v0.1.0-beta.11 lapis-extension-sidecar.md "Events (engine to Service)").
//!
//! Only the members the service uses are required; a missing or mistyped required member
//! drops the event ([`Parsed::Ignored`], logged by type only). Required per type:
//!
//! - `runStarted`: `gameId`, `runId`, `pids` (focus), `startedAtMs` (elapsed time, choice of
//!   the run to show); `attributes` absent is empty, any other non-object drops the event.
//! - `runPidsChanged`: `gameId`, `runId`, `pids`.
//! - `runEnded`: `gameId`, `runId`. `endedAtMs` and `sessionSeconds` are read when present
//!   (mistyped = absent) but never needed: an end must never be lost.
//! - `runAttributesChanged`: `gameId`, `runId`, `attributes` (an object).
//! - `richPresence`: `gameId`, `runId`. `platform` and `status` are optional (mistyped =
//!   absent); `fields` absent is empty, a non-object `fields` drops the event.
//! - `achievementUnlocked`: `gameId`, `apiName`, `unlockedAtMs` (the flash timer);
//!   `displayName` and `source` optional.
//! - `gameChanged`, `gameExtensionSettingsChanged`: `gameId`. `eventsDropped`: `count`.
//!
//! Non-string values of string maps are skipped; unknown types and `statsUpdated` are
//! [`Parsed::Unknown`] (ignored silently).

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use super::{string, string_map, uint};

/// One run event, typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServiceEvent {
    RunStarted {
        game_id: String,
        run_id: String,
        pids: Vec<u32>,
        started_at_ms: u64,
        attributes: BTreeMap<String, String>,
    },
    RunPidsChanged {
        game_id: String,
        run_id: String,
        pids: Vec<u32>,
    },
    RunEnded {
        game_id: String,
        run_id: String,
        ended_at_ms: Option<u64>,
        session_seconds: Option<u64>,
    },
    RunAttributesChanged {
        game_id: String,
        run_id: String,
        attributes: BTreeMap<String, String>,
    },
    RichPresence {
        game_id: String,
        run_id: String,
        platform: Option<String>,
        status: Option<String>,
        fields: BTreeMap<String, String>,
    },
    AchievementUnlocked {
        game_id: String,
        api_name: String,
        display_name: Option<String>,
        unlocked_at_ms: u64,
        source: Option<String>,
    },
    GameChanged {
        game_id: String,
    },
    GameExtensionSettingsChanged {
        game_id: String,
    },
    EventsDropped {
        count: u64,
    },
}

/// The outcome of parsing one `event`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Parsed {
    Event(ServiceEvent),
    /// An unknown type, `statsUpdated`, or params without a string `type`.
    Unknown,
    /// A known type with a missing or mistyped required member.
    Ignored(String),
}

/// The process ids of a `pids` member: every item must be a `u32`.
fn pids(obj: &Map<String, Value>) -> Option<Vec<u32>> {
    obj.get("pids")?
        .as_array()?
        .iter()
        .map(|v| v.as_u64().and_then(|n| u32::try_from(n).ok()))
        .collect()
}

/// A string map member that may be absent (empty); anything but an object drops the event.
fn optional_map(obj: &Map<String, Value>, key: &str) -> Option<BTreeMap<String, String>> {
    match obj.get(key) {
        None => Some(BTreeMap::new()),
        some => string_map(some),
    }
}

fn typed(kind: &str, obj: &Map<String, Value>) -> Option<ServiceEvent> {
    let game_id = || string(obj, "gameId");
    let run_id = || string(obj, "runId");
    Some(match kind {
        "runStarted" => ServiceEvent::RunStarted {
            game_id: game_id()?,
            run_id: run_id()?,
            pids: pids(obj)?,
            started_at_ms: uint(obj, "startedAtMs")?,
            attributes: optional_map(obj, "attributes")?,
        },
        "runPidsChanged" => ServiceEvent::RunPidsChanged {
            game_id: game_id()?,
            run_id: run_id()?,
            pids: pids(obj)?,
        },
        "runEnded" => ServiceEvent::RunEnded {
            game_id: game_id()?,
            run_id: run_id()?,
            ended_at_ms: uint(obj, "endedAtMs"),
            session_seconds: uint(obj, "sessionSeconds"),
        },
        "runAttributesChanged" => ServiceEvent::RunAttributesChanged {
            game_id: game_id()?,
            run_id: run_id()?,
            attributes: string_map(obj.get("attributes"))?,
        },
        "richPresence" => ServiceEvent::RichPresence {
            game_id: game_id()?,
            run_id: run_id()?,
            platform: string(obj, "platform"),
            status: string(obj, "status"),
            fields: optional_map(obj, "fields")?,
        },
        "achievementUnlocked" => ServiceEvent::AchievementUnlocked {
            game_id: game_id()?,
            api_name: string(obj, "apiName")?,
            display_name: string(obj, "displayName"),
            unlocked_at_ms: uint(obj, "unlockedAtMs")?,
            source: string(obj, "source"),
        },
        "gameChanged" => ServiceEvent::GameChanged {
            game_id: game_id()?,
        },
        "gameExtensionSettingsChanged" => ServiceEvent::GameExtensionSettingsChanged {
            game_id: game_id()?,
        },
        "eventsDropped" => ServiceEvent::EventsDropped {
            count: uint(obj, "count")?,
        },
        _ => return None,
    })
}

/// The event types handled (`statsUpdated` is delivered but not used).
pub const KNOWN_TYPES: [&str; 9] = [
    "runStarted",
    "runPidsChanged",
    "runEnded",
    "runAttributesChanged",
    "richPresence",
    "achievementUnlocked",
    "gameChanged",
    "gameExtensionSettingsChanged",
    "eventsDropped",
];

/// Parses the params of one `event` notification.
pub fn parse(params: &Value) -> Parsed {
    let Some(obj) = params.as_object() else {
        return Parsed::Unknown;
    };
    let Some(kind) = obj.get("type").and_then(Value::as_str) else {
        return Parsed::Unknown;
    };
    if !KNOWN_TYPES.contains(&kind) {
        return Parsed::Unknown;
    }
    match typed(kind, obj) {
        Some(event) => Parsed::Event(event),
        None => Parsed::Ignored(kind.to_owned()),
    }
}
