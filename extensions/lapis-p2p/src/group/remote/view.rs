//! The status of the bound instance and RFC 3339 times for `lastPullAt`.

use super::{DaemonSource, GroupRemote};
use crate::group::{MemberState, MemberView};

/// The kind of status; the wire maps it to a state, code and action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusKind {
    /// Connected, every member online and answering (or no member).
    Ok,
    /// Connected, at least one member offline or stuck.
    Degraded,
    /// The daemon is not reachable (or its events connection was lost).
    Offline,
    /// No usable daemon address in the extension config.
    NotConfigured,
    /// The store failed (for example share `lapis-sync` points elsewhere).
    Failed,
}

/// `status` of the bound instance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusView {
    pub kind: StatusKind,
    pub message: Option<String>,
    /// Sorted by device id.
    pub members: Vec<MemberView>,
}

impl StatusView {
    /// What `statusChanged` compares: the kind and each member's state.
    pub fn key(&self) -> (StatusKind, Vec<(String, MemberState)>) {
        let members = self
            .members
            .iter()
            .map(|m| (m.device_id.clone(), m.state))
            .collect();
        (self.kind, members)
    }
}

impl GroupRemote {
    /// The status now (one `v1.peers.list` when connected); never fails.
    pub(crate) fn view(&mut self) -> StatusView {
        let simple = |kind, message: String| StatusView {
            kind,
            message: Some(message),
            members: Vec::new(),
        };
        if let Some(why) = &self.unsaved {
            return simple(StatusKind::Failed, why.clone());
        }
        if let DaemonSource::NotConfigured(why) = &self.source {
            return simple(StatusKind::NotConfigured, why.clone());
        }
        let Some(store) = self.link.store.as_mut() else {
            let kind = if self.link.unreachable() {
                StatusKind::Offline
            } else {
                StatusKind::Failed
            };
            return simple(kind, self.link.offline_error().message);
        };
        let st = store.status();
        let (kind, message) = match st.state.as_str() {
            "daemonUnavailable" => (StatusKind::Offline, st.message),
            "error" => (StatusKind::Failed, st.message),
            _ => {
                let total = st.members.len();
                let away = st
                    .members
                    .iter()
                    .filter(|m| matches!(m.state, MemberState::Offline | MemberState::Stuck))
                    .count();
                if away == 0 {
                    (StatusKind::Ok, None)
                } else {
                    let message = format!("{away} of {total} devices are offline or not answering");
                    (StatusKind::Degraded, Some(message))
                }
            }
        };
        for note in &st.notes {
            self.notices.note(note);
        }
        StatusView {
            kind,
            message,
            members: st.members,
        }
    }
}

/// `YYYY-MM-DDTHH:MM:SSZ` for Unix millis (UTC, whole seconds).
pub fn rfc3339(ms: u64) -> String {
    let secs = ms / 1000;
    let (days, rem) = (secs / 86_400, secs % 86_400);
    let (h, m, s) = (rem / 3600, rem % 3600 / 60, rem % 60);
    // Days to a civil date (H. Hinnant's algorithm), for days since 1970-01-01.
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{h:02}:{m:02}:{s:02}Z")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc3339_dates() {
        assert_eq!(rfc3339(0), "1970-01-01T00:00:00Z");
        assert_eq!(rfc3339(1_709_164_800_000), "2024-02-29T00:00:00Z");
        assert_eq!(rfc3339(1_797_422_400_999), "2026-12-16T12:00:00Z");
        assert_eq!(rfc3339(951_782_399_000), "2000-02-28T23:59:59Z");
        assert_eq!(rfc3339(4_107_542_400_000), "2100-03-01T00:00:00Z");
    }
}
