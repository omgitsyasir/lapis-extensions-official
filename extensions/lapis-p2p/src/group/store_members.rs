//! Membership calls of `GroupStore` and its status notes.

use super::ids::check_device_id;
use super::membership::Member;
use super::pairing::{self, Invite};
use super::store::{now_ms, GroupStore};
use super::{GroupError, Result};

impl GroupStore {
    /// Starts an invite; carry the returned `uri` to the other device.
    pub fn invite(&mut self, ttl_seconds: Option<u32>) -> Result<Invite> {
        pairing::invite(&*self.daemon, &mut self.invites, ttl_seconds)
    }

    /// Accepts another device's invite and makes it a member.
    pub fn accept_invite(&mut self, uri: &str, name: Option<&str>) -> Result<Member> {
        let member = pairing::accept_invite(&*self.daemon, &mut self.members, uri, name, now_ms())?;
        self.ensure_peers()?;
        Ok(member)
    }

    pub fn cancel_invite(&mut self, session_id: &str) -> Result<()> {
        pairing::cancel_invite(&*self.daemon, &mut self.invites, session_id)
    }

    /// Makes an already paired peer a member (role `full`).
    pub fn promote(&mut self, device_id: &str, name: Option<&str>) -> Result<Member> {
        let member = pairing::promote(&*self.daemon, &mut self.members, device_id, name, now_ms())?;
        self.ensure_peers()?;
        Ok(member)
    }

    /// Cancels the device's pulls, unpairs it and forgets it.
    pub fn remove_device(&mut self, device_id: &str) -> Result<()> {
        check_device_id(device_id)?;
        if !self.members.contains(device_id) {
            return Err(GroupError::not_member(format!(
                "{device_id} is not a member"
            )));
        }
        let pending: Vec<String> = self
            .peers
            .get(device_id)
            .map(|rt| rt.state.pending.iter().map(|p| p.id.clone()).collect())
            .unwrap_or_default();
        for id in pending {
            self.cancel(device_id, &id);
        }
        self.peers.remove(device_id);
        pairing::remove_device(&*self.daemon, &self.dirs, &mut self.members, device_id)?;
        self.outbox.hints.forget(&self.dirs, device_id);
        self.outbox.save(&self.dirs)
    }

    /// Keeps a note for `status` (deduplicated, the newest 8).
    pub(crate) fn note_once(&mut self, note: String) {
        self.notes.retain(|n| *n != note);
        self.notes.push(note);
        if self.notes.len() > 8 {
            self.notes.remove(0);
        }
    }

    pub fn members(&self) -> Vec<Member> {
        self.members.members.clone()
    }
}
