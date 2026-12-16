//! Who is in the group: every paired daemon peer with role `full` or `admin`, read live from
//! `v1.peers.list`. Pairing and roles belong to the host (the launcher); this code never
//! pairs, promotes or removes a device and keeps no membership record of its own.

use serde::Serialize;

use super::ids::valid_device_id;
use super::store::GroupStore;
use super::{is_member_role, Result, LEGACY_CONFIG_PATH};
use crate::daemon::api::{config_get, config_unset};
use crate::daemon::types::PeerStatus;
use crate::daemon::{Daemon, RpcError};

/// One device of the group.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Member {
    pub device_id: String,
    /// The name the daemon has for it (may be empty).
    pub name: String,
    /// `full` or `admin`.
    pub role: String,
}

/// The other devices of the group (this device is never listed), sorted by device id.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Membership {
    pub members: Vec<Member>,
    /// Member-role peers skipped because their device id is invalid.
    pub skipped: usize,
}

impl Membership {
    /// The members among the daemon's peers.
    pub fn from_peers(self_id: &str, peers: &[PeerStatus]) -> Membership {
        let mut out = Membership::default();
        for p in peers
            .iter()
            .filter(|p| is_member_role(&p.role) && p.device_id != self_id)
        {
            if !valid_device_id(&p.device_id) {
                out.skipped += 1;
                continue;
            }
            if out.contains(&p.device_id) {
                continue;
            }
            out.members.push(Member {
                device_id: p.device_id.clone(),
                name: p.name.clone(),
                role: p.role.clone(),
            });
        }
        out.members.sort_by(|a, b| a.device_id.cmp(&b.device_id));
        out
    }

    pub fn contains(&self, device_id: &str) -> bool {
        self.members.iter().any(|m| m.device_id == device_id)
    }

    pub fn ids(&self) -> Vec<String> {
        self.members.iter().map(|m| m.device_id.clone()).collect()
    }
}

impl GroupStore {
    /// Applies one successful `v1.peers.list`: a member that is gone or no longer `full` or
    /// `admin` has its pulls cancelled, its folder deleted and its hint state forgotten; new
    /// members get their runtime state loaded. Returns the dropped ids.
    pub(crate) fn refresh_members(&mut self, list: &[PeerStatus]) -> Result<Vec<String>> {
        let next = Membership::from_peers(&self.cfg.self_id, list);
        let dropped: Vec<String> = self
            .members
            .ids()
            .into_iter()
            .filter(|id| !next.contains(id))
            .collect();
        for id in &dropped {
            let pending: Vec<String> = self
                .peers
                .get(id)
                .map(|rt| rt.state.pending.iter().map(|p| p.id.clone()).collect())
                .unwrap_or_default();
            for pull in pending {
                self.cancel(id, &pull);
            }
            self.peers.remove(id);
            match std::fs::remove_dir_all(self.dirs.peer(id)) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                _ => {}
            }
            self.outbox.hints.forget(&self.dirs, id);
        }
        self.members = next;
        if !dropped.is_empty() {
            self.outbox.save(&self.dirs)?;
        }
        self.ensure_peers()?;
        Ok(dropped)
    }

    /// The members as of the last successful `v1.peers.list`.
    pub fn members(&self) -> Vec<Member> {
        self.members.members.clone()
    }
}

fn not_found(e: &RpcError) -> bool {
    matches!(e, RpcError::Rpc { code: -32602, message } if message.contains("config path not found"))
}

/// Deletes the membership record P5-ext-02a kept in the daemon config, if one is left.
/// Returns a note when reading or deleting it failed (never fatal).
pub fn delete_legacy_record(d: &dyn Daemon) -> Option<String> {
    match config_get(d, Some(LEGACY_CONFIG_PATH)) {
        Err(e) if not_found(&e) => None,
        Err(e) => Some(format!("the old member record could not be read: {e}")),
        Ok(_) => config_unset(d, LEGACY_CONFIG_PATH)
            .err()
            .map(|e| format!("the old member record could not be deleted: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peer(id: &str, role: &str) -> PeerStatus {
        PeerStatus {
            device_id: id.into(),
            name: format!("n-{id}"),
            role: role.into(),
            ..PeerStatus::default()
        }
    }

    #[test]
    fn full_and_admin_peers_are_members() {
        let peers = [
            peer("DEVC-CCCC", "admin"),
            peer("DEVB-BBBB", "full"),
            peer("DEVD-DDDD", "restricted"),
            peer("DEVA-AAAA", "full"),
            peer("../evil", "full"),
            peer("DEVE-EEEE", ""),
        ];
        let m = Membership::from_peers("DEVA-AAAA", &peers);
        assert_eq!(m.ids(), ["DEVB-BBBB", "DEVC-CCCC"]);
        assert_eq!(m.skipped, 1);
        assert_eq!(m.members[1].role, "admin");
        assert_eq!(m.members[0].name, "n-DEVB-BBBB");
        assert!(m.contains("DEVB-BBBB") && !m.contains("DEVD-DDDD"));
        assert_eq!(Membership::from_peers("X", &[]), Membership::default());
    }
}
