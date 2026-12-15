//! `GroupStore::status`: a snapshot that never fails.

use serde::Serialize;

use super::store::GroupStore;
use super::{GroupError, GroupErrorCode};
use crate::daemon::api::peers_list;

/// One member as `status` reports it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerView {
    pub device_id: String,
    pub name: String,
    /// The daemon's role for it (`full` for a healthy member; empty when not paired).
    pub role: String,
    pub online: bool,
    pub known_head: u64,
    pub fetched_seq: u64,
    pub pending_pulls: usize,
    /// A hint to it has been in flight longer than `stale_after`, so it may not hear about
    /// new pushes until the daemon ends that transfer.
    pub degraded: bool,
}

/// `{state: ok|daemonUnavailable|error, code?, message?, transferDirectory, peers}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupStatus {
    pub state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// `false` means events-only mode: no receive folder to scan for hints.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transfer_directory: Option<bool>,
    pub peers: Vec<PeerView>,
    /// Problems that do not stop the store: skipped members, a failed prune, stuck hints.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
}

impl GroupStore {
    /// The state of the daemon and every member, from one `v1.peers.list`.
    pub fn status(&mut self) -> GroupStatus {
        let listed = if self.lost {
            Err(GroupError::daemon_unavailable(
                "the daemon events connection was lost",
            ))
        } else {
            peers_list(&*self.daemon).map_err(GroupError::from)
        };
        let (list, problem) = match listed {
            Ok(list) => (list, self.last_error.clone()),
            Err(e) => (Vec::new(), Some(e)),
        };
        let problem = problem.or_else(|| {
            self.invites
                .last_failure
                .as_ref()
                .map(|r| GroupError::pair_failed(r.clone()))
        });
        let state = match &problem {
            None => "ok",
            Some(e) if e.code == GroupErrorCode::DaemonUnavailable => "daemonUnavailable",
            Some(_) => "error",
        };
        let now = self.clock.now();
        let stale = self.cfg.limits.stale_after;
        let stuck = |id: &str| {
            let flight = self
                .outbox
                .hints
                .peers
                .get(id)
                .and_then(|h| h.in_flight.as_ref());
            flight
                .and_then(|f| self.hint_started.get(&f.transfer_id))
                .is_some_and(|t| now.saturating_sub(*t) > stale)
        };
        let mut notes = self.notes.clone();
        let peers: Vec<PeerView> = self
            .members
            .members
            .iter()
            .map(|m| {
                let listed = list.iter().find(|p| p.device_id == m.device_id);
                let rt = self.peers.get(&m.device_id);
                PeerView {
                    device_id: m.device_id.clone(),
                    name: m.name.clone(),
                    role: listed.map(|p| p.role.clone()).unwrap_or_default(),
                    online: listed.is_some_and(|p| p.online()),
                    known_head: rt.map_or(0, |r| r.state.known_head),
                    fetched_seq: rt.map_or(0, |r| r.state.fetched_seq),
                    pending_pulls: rt.map_or(0, |r| r.state.pending.len()),
                    degraded: stuck(&m.device_id),
                }
            })
            .collect();
        for p in peers.iter().filter(|p| p.degraded) {
            notes.push(format!(
                "a hint to {} has been in flight for more than {} s",
                p.device_id,
                stale.as_secs()
            ));
        }
        GroupStatus {
            state: state.to_owned(),
            code: problem.as_ref().map(|e| e.code.as_str().to_owned()),
            message: problem.map(|e| e.message),
            transfer_directory: Some(self.transfer_dir.is_some()),
            peers,
            notes,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_camel_case() {
        let status = GroupStatus {
            state: "ok".into(),
            code: None,
            message: None,
            transfer_directory: Some(false),
            peers: vec![PeerView {
                device_id: "DEVA-AAAA".into(),
                name: "A".into(),
                role: "full".into(),
                online: true,
                known_head: 3,
                fetched_seq: 2,
                pending_pulls: 1,
                degraded: false,
            }],
            notes: vec![],
        };
        let json = serde_json::to_value(&status).unwrap();
        assert_eq!(
            json,
            serde_json::json!({"state":"ok","transferDirectory":false,"peers":[{
                "deviceId":"DEVA-AAAA","name":"A","role":"full","online":true,
                "knownHead":3,"fetchedSeq":2,"pendingPulls":1,"degraded":false}]})
        );
    }
}
