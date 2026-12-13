//! The sidecar's `driverState` (DESIGN section 7).

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::actions::validate_actions;
use crate::share::{game_share, is_tree_hash};

/// The largest `driverState` string.
pub const STATE_MAX: usize = 64 * 1024;

/// Where an acquire is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    Pull,
    Finalize,
    Done,
}

/// What is delivered on success.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Content {
    pub actions: Vec<Value>,
    #[serde(default)]
    pub version: Value,
}

/// The whole state, re-sent on every save.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriverState {
    pub v: u32,
    pub peer: String,
    pub share: String,
    pub tree_hash: String,
    pub content: Content,
    pub transfer_id: Option<String>,
    pub phase: Phase,
}

/// Parses and validates a saved state. Any problem is an error (`p2p.no-offer` when absent,
/// `p2p.bad-offer` when the actions are invalid; the caller tells them apart by [`Problem`]).
pub fn parse(state: Option<&str>) -> Result<DriverState, Problem> {
    let text = state.ok_or_else(|| Problem::Missing("no driverState".to_owned()))?;
    if text.len() > STATE_MAX {
        return Err(Problem::Missing("driverState is too large".to_owned()));
    }
    let parsed: DriverState = serde_json::from_str(text)
        .map_err(|e| Problem::Missing(format!("driverState is not valid: {e}")))?;
    let missing = |m: &str| Err(Problem::Missing(m.to_owned()));
    if parsed.v != 1 {
        return missing("driverState version is not 1");
    }
    let peer_ok = !parsed.peer.is_empty()
        && parsed.peer.len() <= 128
        && parsed
            .peer
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-');
    if !peer_ok {
        return missing("driverState peer is not valid");
    }
    if !is_tree_hash(&parsed.tree_hash)
        || game_share(&parsed.tree_hash) != Some(parsed.share.clone())
    {
        return missing("driverState share or treeHash is not valid");
    }
    validate_actions(&parsed.content.actions).map_err(Problem::Bad)?;
    Ok(parsed)
}

/// Why a state was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// Missing or unreadable: `p2p.no-offer`.
    Missing(String),
    /// Readable but the offer is invalid: `p2p.bad-offer`.
    Bad(String),
}

impl DriverState {
    /// The JSON text to hand to the host.
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}
