//! Runs the engine against the daemon: issues and cancels pulls, routes transfer events to
//! pending pulls and hints, scans the mailbox and reconciles after dropped events. Verifying
//! and admitting finished files is in `admit`.

use std::collections::BTreeMap;
use std::time::Duration;

use super::admit::PeerRt;
use super::engine::{self, Outcome, PeerView, Step};
use super::hints::name_from_event;
use super::pairing::on_pair_event;
use super::peer_state::{PendingPull, PullKind};
use super::store::{now_ms, GroupStore, PassReport};
use super::{GroupError, Result};
use crate::daemon::api::peers_list;
use crate::daemon::api_transfer::{transfer_cancel, transfer_list, transfer_pull_file, PullFile};
use crate::daemon::types::TransferStatus;
use crate::daemon::{DaemonInput, Event};

/// Online state per device, from one `v1.peers.list`.
pub(crate) type Online = BTreeMap<String, bool>;

fn millis(d: Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}

fn outcome_of(state: &str, reason: &str) -> Outcome {
    if reason.contains("share not available") {
        Outcome::ShareUnavailable
    } else if state == "cancelled" {
        Outcome::Cancelled
    } else {
        Outcome::Failed(format!("{state}: {reason}"))
    }
}

impl GroupStore {
    /// Takes every queued event; a lost connection marks the daemon unavailable.
    pub(crate) fn drain_events(&mut self) -> Vec<Event> {
        let mut events = Vec::new();
        while let Ok(input) = self.events.try_recv() {
            match input {
                DaemonInput::Event(event) => events.push(event),
                DaemonInput::Lost => self.lost = true,
            }
        }
        events
    }

    pub(crate) fn online(&self) -> Result<Online> {
        Ok(peers_list(&*self.daemon)?
            .into_iter()
            .map(|p| {
                let online = p.online();
                (p.device_id, online)
            })
            .collect())
    }

    /// Loads (once) the runtime state of every member.
    pub(crate) fn ensure_peers(&mut self) -> Result<()> {
        for id in self.members.ids() {
            if !self.peers.contains_key(&id) {
                let rt = PeerRt::load(&self.dirs, &id)?;
                self.peers.insert(id, rt);
            }
        }
        self.peers.retain(|id, _| self.members.contains(id));
        Ok(())
    }

    fn find_pull(&self, id: &str) -> Option<String> {
        self.peers
            .iter()
            .find(|(_, rt)| rt.state.pending.iter().any(|p| p.id == id))
            .map(|(peer, _)| peer.clone())
    }

    pub(crate) fn on_event(&mut self, event: &Event, report: &mut PassReport) -> Result<()> {
        let t = event.transfer().unwrap_or_default();
        match event.kind.as_str() {
            "transfer.accepted" | "transfer.progress" => {
                let now = millis(self.clock.now());
                for rt in self.peers.values_mut() {
                    for p in rt.state.pending.iter_mut().filter(|p| p.id == t.id) {
                        p.started_at_ms = Some(now);
                    }
                }
            }
            "transfer.completed" => self.on_transfer_end(&t.id, None, report)?,
            "transfer.failed" => {
                let f = event.failed().unwrap_or_default();
                let outcome = outcome_of(&f.state, &f.reason);
                self.on_transfer_end(&t.id, Some(outcome), report)?;
            }
            "pair.succeeded" | "pair.failed" => {
                on_pair_event(
                    &*self.daemon,
                    &mut self.members,
                    &mut self.invites,
                    event,
                    now_ms(),
                )?;
                self.ensure_peers()?;
            }
            "events.dropped" => self.reconcile(report)?,
            _ => {}
        }
        if event.kind == "transfer.completed" && self.transfer_dir.is_none() {
            // Events-only mode: the name carries the hint.
            if let Some((device, seq)) = name_from_event(&t.name) {
                if device == t.device_id {
                    if let Some(rt) = self.peers.get_mut(&device) {
                        rt.state.note_hint(seq);
                        report.hints_seen += 1;
                        self.event_hints.push(t.id.clone());
                    }
                }
            }
        }
        Ok(())
    }

    /// Routes the end of a transfer by id. `None` means completed.
    fn on_transfer_end(
        &mut self,
        id: &str,
        failed: Option<Outcome>,
        report: &mut PassReport,
    ) -> Result<()> {
        if id.is_empty() {
            return Ok(());
        }
        if let Some(peer) = self.find_pull(id) {
            let outcome = failed.unwrap_or(Outcome::Completed);
            return self.on_pull_end(&peer, id, &outcome, report);
        }
        let self_id = self.cfg.self_id.clone();
        if self
            .outbox
            .hints
            .on_outgoing(&self.dirs, &self_id, id, failed.is_none())
        {
            self.hint_started.remove(id);
            self.outbox.save(&self.dirs)?;
        }
        Ok(())
    }

    fn on_pull_end(
        &mut self,
        peer: &str,
        id: &str,
        outcome: &Outcome,
        report: &mut PassReport,
    ) -> Result<()> {
        let Some(rt) = self.peers.get_mut(peer) else {
            return Ok(());
        };
        let Some(kind) = engine::on_outcome(&mut rt.state, id, outcome) else {
            return Ok(());
        };
        if *outcome == Outcome::Completed {
            self.admit_file(peer, &kind, report)
        } else {
            self.discard(peer, &kind);
            Ok(())
        }
    }

    /// Lists transfers once and settles pending pulls and in-flight hints whose end was
    /// missed (after `events.dropped`, and on `open` for hints a previous process sent).
    pub(crate) fn reconcile(&mut self, report: &mut PassReport) -> Result<()> {
        let list: BTreeMap<String, TransferStatus> = transfer_list(&*self.daemon)?
            .into_iter()
            .map(|t| (t.id.clone(), t))
            .collect();
        let end = |id: &str| -> Option<Option<Outcome>> {
            match list.get(id) {
                None => Some(Some(Outcome::Failed(
                    "the daemon forgot the transfer".into(),
                ))),
                Some(t) if t.state == "completed" => Some(None),
                Some(t) if matches!(t.state.as_str(), "failed" | "cancelled" | "rejected") => Some(
                    Some(outcome_of(&t.state, t.error.as_deref().unwrap_or_default())),
                ),
                Some(_) => None,
            }
        };
        let mut ended = Vec::new();
        for rt in self.peers.values() {
            ended.extend(
                rt.state
                    .pending
                    .iter()
                    .filter_map(|p| end(&p.id).map(|o| (p.id.clone(), o))),
            );
        }
        for state in self.outbox.hints.peers.values() {
            if let Some(f) = &state.in_flight {
                ended.extend(end(&f.transfer_id).map(|o| (f.transfer_id.clone(), o)));
            }
        }
        for (id, outcome) in ended {
            self.on_transfer_end(&id, outcome, report)?;
        }
        Ok(())
    }

    /// Starts one pull.
    pub(crate) fn issue(&mut self, peer: &str, kind: PullKind) -> Result<()> {
        let dir = match (&kind, kind.incoming_kind()) {
            (_, Some(sub)) => self.dirs.incoming(peer, sub),
            (PullKind::Blob { hash }, None) => self.dirs.blob_incoming(hash),
            _ => return Ok(()),
        };
        std::fs::create_dir_all(&dir)?;
        let share_ref = kind.share_ref();
        let pull = PullFile {
            peer,
            share_ref: &share_ref,
            directory: &dir,
            auto_sources: matches!(kind, PullKind::Blob { .. }),
        };
        let status = transfer_pull_file(&*self.daemon, &pull)?;
        if status.id.is_empty() {
            return Err(GroupError::daemon_error(
                "the daemon returned no transfer id",
            ));
        }
        let started = Some(millis(self.clock.now()));
        if let Some(rt) = self.peers.get_mut(peer) {
            rt.state.pending.push(PendingPull {
                id: status.id,
                kind,
                started_at_ms: started,
            });
        }
        Ok(())
    }

    /// Cancels a pull (best effort) and forgets it.
    pub(crate) fn cancel(&mut self, peer: &str, id: &str) {
        let _ = transfer_cancel(&*self.daemon, id);
        if let Some(rt) = self.peers.get_mut(peer) {
            if let Some(kind) = engine::on_outcome(&mut rt.state, id, &Outcome::Cancelled) {
                self.discard(peer, &kind);
            }
        }
    }

    /// Plans and drives every member within the per-pass bounds.
    pub(crate) fn drive(&mut self, online: &Online, report: &mut PassReport) -> Result<()> {
        let mut budget = self.cfg.limits.max_new_pulls_per_pass;
        let now = self.clock.now();
        for id in self.members.ids() {
            let Some(rt) = self.peers.get(&id) else {
                continue;
            };
            let view = PeerView {
                online: online.get(&id).copied().unwrap_or(false),
                now,
            };
            let steps = engine::plan(&rt.state, &view, &self.cfg.limits, &|s| rt.entry(s));
            for step in steps {
                match step {
                    Step::Cancel { id: pull } => {
                        self.cancel(&id, &pull);
                        report.pulls_cancelled += 1;
                    }
                    Step::Pull(_) if budget == 0 => {}
                    Step::Pull(kind) => match self.issue(&id, kind) {
                        Ok(()) => {
                            budget -= 1;
                            report.pulls_started += 1;
                        }
                        Err(e) => self.note(e)?,
                    },
                }
            }
        }
        Ok(())
    }

    pub(crate) fn save_peers(&self) -> Result<()> {
        for rt in self.peers.values() {
            rt.state.save(&self.dirs)?;
        }
        Ok(())
    }
}
