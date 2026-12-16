//! `GroupStore::status`: a snapshot that never fails.

use serde::Serialize;

use super::membership::Membership;
use super::store::GroupStore;
use super::{GroupError, GroupErrorCode};
use crate::daemon::api::peers_list;

/// How a member is doing, as this device sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum MemberState {
    /// Online, and every op its newest known head lists has been fetched.
    Ok,
    /// Online, with ops still to fetch (`headSeq > fetchedSeq`).
    Behind,
    /// Not connected.
    Offline,
    /// A hint to it has been in flight longer than `stale_after`, so it may not hear about
    /// new pushes until the daemon ends that transfer.
    Stuck,
}

impl MemberState {
    pub fn as_str(self) -> &'static str {
        match self {
            MemberState::Ok => "ok",
            MemberState::Behind => "behind",
            MemberState::Offline => "offline",
            MemberState::Stuck => "stuck",
        }
    }
}

/// One member as `status` reports it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemberView {
    pub device_id: String,
    pub name: String,
    /// The daemon's role for it: `full` or `admin`.
    pub role: String,
    pub online: bool,
    /// The engine device id its newest verified head carries.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub engine_device_id: Option<String>,
    /// Wall-clock Unix millis of the last verified file admitted from it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_pull_at_ms: Option<u64>,
    /// Its newest verified head seq.
    pub head_seq: u64,
    pub fetched_seq: u64,
    pub pending_pulls: usize,
    pub state: MemberState,
}

/// `{state: ok|daemonUnavailable|error, code?, message?, transferDirectory, members}`.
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
    pub members: Vec<MemberView>,
    /// Problems that do not stop the store: skipped members, a failed prune, stuck hints.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
}

impl GroupStore {
    /// The state of the daemon and every member, from one `v1.peers.list` (the members are
    /// the ones that list names; a failed list shows the last known members offline).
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
        let members = if problem
            .as_ref()
            .is_some_and(|e| e.code == GroupErrorCode::DaemonUnavailable)
        {
            self.members.clone()
        } else {
            Membership::from_peers(&self.cfg.self_id, &list)
        };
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
        let views: Vec<MemberView> = members
            .members
            .iter()
            .map(|m| {
                let online = list
                    .iter()
                    .any(|p| p.device_id == m.device_id && p.online());
                let rt = self.peers.get(&m.device_id);
                let head_seq = rt.map_or(0, |r| r.state.known_head);
                let fetched_seq = rt.map_or(0, |r| r.state.fetched_seq);
                let state = if !online {
                    MemberState::Offline
                } else if stuck(&m.device_id) {
                    MemberState::Stuck
                } else if head_seq > fetched_seq {
                    MemberState::Behind
                } else {
                    MemberState::Ok
                };
                MemberView {
                    device_id: m.device_id.clone(),
                    name: m.name.clone(),
                    role: m.role.clone(),
                    online,
                    engine_device_id: rt.and_then(|r| r.state.engine_device_id.clone()),
                    last_pull_at_ms: rt.and_then(|r| r.state.last_pull_at_ms),
                    head_seq,
                    fetched_seq,
                    pending_pulls: rt.map_or(0, |r| r.state.pending.len()),
                    state,
                }
            })
            .collect();
        for p in views.iter().filter(|p| p.state == MemberState::Stuck) {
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
            members: views,
            notes,
        }
    }

    /// Keeps a note for `status` (deduplicated, the newest 8).
    pub(crate) fn note_once(&mut self, note: String) {
        self.notes.retain(|n| *n != note);
        self.notes.push(note);
        if self.notes.len() > 8 {
            self.notes.remove(0);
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
            members: vec![MemberView {
                device_id: "DEVA-AAAA".into(),
                name: "A".into(),
                role: "full".into(),
                online: true,
                engine_device_id: Some("9e2a0000-0000-4000-8000-000000000001".into()),
                last_pull_at_ms: None,
                head_seq: 3,
                fetched_seq: 2,
                pending_pulls: 1,
                state: MemberState::Behind,
            }],
            notes: vec![],
        };
        let json = serde_json::to_value(&status).unwrap();
        assert_eq!(
            json,
            serde_json::json!({"state":"ok","transferDirectory":false,"members":[{
                "deviceId":"DEVA-AAAA","name":"A","role":"full","online":true,
                "engineDeviceId":"9e2a0000-0000-4000-8000-000000000001",
                "headSeq":3,"fetchedSeq":2,"pendingPulls":1,"state":"behind"}]})
        );
        for (s, w) in [
            (MemberState::Ok, "ok"),
            (MemberState::Offline, "offline"),
            (MemberState::Stuck, "stuck"),
        ] {
            assert_eq!(serde_json::to_value(s).unwrap(), w);
            assert_eq!(s.as_str(), w);
        }
    }
}
