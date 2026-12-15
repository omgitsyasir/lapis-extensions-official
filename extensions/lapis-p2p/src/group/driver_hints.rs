//! The hint side of a pass: reading the mailbox and sending due hints.

use super::driver::Online;
use std::path::PathBuf;

use super::hints::scan_mailbox;
use super::store::{GroupStore, PassReport};
use super::{GroupError, GroupErrorCode, Result};
use crate::daemon::api_transfer::transfer_list;

impl GroupStore {
    /// Events-only mode: finds where the daemon put the hints named in `transfer.completed`
    /// events (its default receive folder) from one `v1.transfer.list`, so `scan` reads and
    /// deletes them there.
    pub(crate) fn learn_mailbox(&mut self, hint_ids: &[String]) -> Result<()> {
        if self.transfer_dir.is_some() || hint_ids.is_empty() {
            return Ok(());
        }
        for t in transfer_list(&*self.daemon)? {
            let dir = t.directory.as_deref().map(PathBuf::from);
            if let Some(dir) = dir.filter(|d| d.is_absolute() && hint_ids.contains(&t.id)) {
                self.learned_dir = Some(dir);
            }
        }
        Ok(())
    }

    /// Reads hint files of members from the receive folder, then deletes them.
    pub(crate) fn scan(&mut self, report: &mut PassReport) -> Result<()> {
        let Some(dir) = self
            .transfer_dir
            .clone()
            .or_else(|| self.learned_dir.clone())
        else {
            return Ok(());
        };
        let limits = self.cfg.limits;
        let ids = self.members.ids();
        let found = scan_mailbox(
            &dir,
            &ids,
            limits.max_hint_bytes,
            limits.max_mailbox_entries,
        )?;
        if found.is_empty() {
            return Ok(());
        }
        for hint in &found {
            if let Some(rt) = self.peers.get_mut(&hint.device_id) {
                rt.state.note_hint(hint.seq);
                report.hints_seen += 1;
            }
        }
        self.save_peers()?;
        for hint in found {
            super::fsx::remove_quiet(&hint.path);
        }
        Ok(())
    }

    /// Sends a hint to every online member that has not seen the newest head.
    pub(crate) fn send_hints(&mut self, online: &Online, report: &mut PassReport) -> Result<()> {
        let head = self.outbox.seq;
        let mut sent = false;
        for id in self.members.ids() {
            let is_online = online.get(&id).copied().unwrap_or(false);
            if !self.outbox.hints.due(&id, head, is_online) {
                continue;
            }
            let self_id = self.cfg.self_id.clone();
            match self
                .outbox
                .hints
                .send(&*self.daemon, &self.dirs, &id, &self_id, head)
            {
                Ok(()) => {
                    let flight = self
                        .outbox
                        .hints
                        .peers
                        .get(&id)
                        .and_then(|h| h.in_flight.as_ref());
                    if let Some(f) = flight {
                        self.hint_started
                            .insert(f.transfer_id.clone(), self.clock.now());
                    }
                    report.hints_sent += 1;
                    sent = true;
                }
                Err(e) => self.note(e)?,
            }
        }
        if sent {
            self.outbox.save(&self.dirs)?;
        }
        Ok(())
    }

    /// Keeps a non-fatal error for `status`; daemon loss stays fatal.
    pub(crate) fn note(&mut self, e: GroupError) -> Result<()> {
        if e.code == GroupErrorCode::DaemonUnavailable {
            return Err(e);
        }
        self.last_error = Some(e);
        Ok(())
    }
}
