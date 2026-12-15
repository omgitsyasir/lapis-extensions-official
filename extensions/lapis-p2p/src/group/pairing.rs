//! Adding and removing devices: invite pairing, the `full` role and the member list.
//!
//! The daemon leaves every newly paired peer `restricted` on both sides and has no notion of
//! a device group, so each side promotes the other itself: the acceptor right after
//! `v1.pair.accept`, the inviter when it sees `pair.succeeded` for its session.

use std::collections::BTreeSet;

use super::ids::check_device_id;
use super::layout::GroupDirs;
use super::membership::{Member, Membership};
use super::{GroupError, Result};
use crate::daemon::api::{
    pair_accept, pair_cancel, pair_start_invite, peer_role, peer_set_name, peers_remove, Role,
};
use crate::daemon::{Daemon, Event};

/// A started invite: carry `uri` to the other device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invite {
    pub session_id: String,
    pub uri: String,
    pub expires_at: String,
}

/// Invites this process started and has not seen finish (in memory only, like the daemon's
/// pairing sessions).
#[derive(Debug, Clone, Default)]
pub struct PendingInvites {
    pub sessions: BTreeSet<String>,
    /// The reason of the last invite that failed for good.
    pub last_failure: Option<String>,
}

/// Saves `members` with `change` applied; memory changes only when the save worked.
fn update(
    d: &dyn Daemon,
    members: &mut Membership,
    change: impl FnOnce(&mut Membership) -> bool,
) -> Result<()> {
    let mut next = members.clone();
    if change(&mut next) {
        next.save(d)?;
        next.skipped = 0;
        *members = next;
    }
    Ok(())
}

fn member(members: &Membership, device_id: &str) -> Result<Member> {
    members
        .members
        .iter()
        .find(|m| m.device_id == device_id)
        .cloned()
        .ok_or_else(|| GroupError::config("the member was not saved"))
}

/// `v1.pair.start` in invite mode.
pub fn invite(d: &dyn Daemon, pending: &mut PendingInvites, ttl: Option<u32>) -> Result<Invite> {
    if ttl.is_some_and(|t| t > 604_800) {
        return Err(GroupError::bad_request(
            "ttl must be at most 604800 seconds",
        ));
    }
    let info = pair_start_invite(d, ttl)?;
    let uri = if info.uri.is_empty() {
        info.code
    } else {
        info.uri
    };
    if info.session_id.is_empty() || uri.is_empty() {
        return Err(GroupError::pair_failed("the daemon returned no invite"));
    }
    pending.sessions.insert(info.session_id.clone());
    Ok(Invite {
        session_id: info.session_id,
        uri,
        expires_at: info.expires_at,
    })
}

/// Accepts an invite from another device, makes it `full` and adds it as a member.
pub fn accept_invite(
    d: &dyn Daemon,
    members: &mut Membership,
    uri: &str,
    name: Option<&str>,
    now_ms: u64,
) -> Result<Member> {
    if uri.is_empty() || uri.len() > 4096 {
        return Err(GroupError::bad_request("invite must be 1 to 4096 bytes"));
    }
    let other = pair_accept(d, uri, name)?;
    check_device_id(&other.device_id)?;
    peer_role(d, &other.device_id, Role::Full)?;
    let label = name.unwrap_or(&other.name).to_owned();
    update(d, members, |m| m.add(&other.device_id, &label, now_ms))?;
    member(members, &other.device_id)
}

/// `v1.pair.cancel`.
pub fn cancel_invite(d: &dyn Daemon, pending: &mut PendingInvites, session_id: &str) -> Result<()> {
    pair_cancel(d, session_id)?;
    pending.sessions.remove(session_id);
    Ok(())
}

/// Makes an already paired peer `full` and a member (idempotent).
pub fn promote(
    d: &dyn Daemon,
    members: &mut Membership,
    device_id: &str,
    name: Option<&str>,
    now_ms: u64,
) -> Result<Member> {
    check_device_id(device_id)?;
    let mut status = peer_role(d, device_id, Role::Full)?;
    if let Some(name) = name.filter(|n| !n.is_empty()) {
        status = peer_set_name(d, device_id, name)?;
    }
    let label = name.unwrap_or(&status.name).to_owned();
    update(d, members, |m| m.add(device_id, &label, now_ms))?;
    member(members, device_id)
}

/// Unpairs a device, drops it from the member list and deletes its local folder. The caller
/// cancels its pending pulls first.
pub fn remove_device(
    d: &dyn Daemon,
    dirs: &GroupDirs,
    members: &mut Membership,
    device_id: &str,
) -> Result<()> {
    check_device_id(device_id)?;
    peers_remove(d, device_id)?;
    update(d, members, |m| m.remove(device_id))?;
    match std::fs::remove_dir_all(dirs.peer(device_id)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

/// Handles `pair.succeeded` / `pair.failed` for invites this process started. Returns the
/// id of a device that became a member.
pub fn on_pair_event(
    d: &dyn Daemon,
    members: &mut Membership,
    pending: &mut PendingInvites,
    event: &Event,
    now_ms: u64,
) -> Result<Option<String>> {
    let Some(data) = event.pair() else {
        return Ok(None);
    };
    if data.session_id.is_empty() || !pending.sessions.contains(&data.session_id) {
        return Ok(None);
    }
    match event.kind.as_str() {
        "pair.succeeded" => {
            pending.sessions.remove(&data.session_id);
            let name = Some(data.name.as_str()).filter(|n| !n.is_empty());
            promote(d, members, &data.device_id, name, now_ms)?;
            Ok(Some(data.device_id))
        }
        "pair.failed" if data.final_ => {
            pending.sessions.remove(&data.session_id);
            pending.last_failure = Some(if data.reason.is_empty() {
                "pairing failed".to_owned()
            } else {
                data.reason
            });
            Ok(None)
        }
        _ => Ok(None),
    }
}
