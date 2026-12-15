//! The member list, kept in the daemon config at [`CONFIG_PATH`]:
//! `{"v":1,"members":[{"deviceId","name","addedAtMs"}]}`.
//!
//! The daemon has no compare-and-swap, so a save is a whole-object `v1.config.set`
//! followed by a verifying read (a documented limit).

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::ids::valid_device_id;
use super::{GroupError, Result, CONFIG_PATH};
use crate::daemon::api::{config_get, config_set};
use crate::daemon::{Daemon, RpcError};

/// One device of the group.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Member {
    pub device_id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub added_at_ms: u64,
}

#[derive(Serialize, Deserialize)]
struct Record {
    v: u32,
    #[serde(default)]
    members: Vec<Member>,
}

/// The other devices of the group (this device is never listed).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Membership {
    pub members: Vec<Member>,
    /// Entries skipped on load because their device id is invalid.
    pub skipped: usize,
}

fn not_found(e: &RpcError) -> bool {
    matches!(e, RpcError::Rpc { code: -32602, message } if message.contains("config path not found"))
}

fn from_value(value: Value) -> Result<Membership> {
    if value.is_null() {
        return Ok(Membership::default());
    }
    let record: Record = serde_json::from_value(value)
        .map_err(|e| GroupError::config(format!("unreadable member list: {e}")))?;
    if record.v != 1 {
        return Err(GroupError::config("unknown member list version"));
    }
    let total = record.members.len();
    let members: Vec<Member> = record
        .members
        .into_iter()
        .filter(|m| valid_device_id(&m.device_id))
        .collect();
    Ok(Membership {
        skipped: total - members.len(),
        members,
    })
}

impl Membership {
    /// Reads the record; a missing one is empty.
    pub fn load(d: &dyn Daemon) -> Result<Membership> {
        match config_get(d, Some(CONFIG_PATH)) {
            Ok(value) => from_value(value),
            Err(e) if not_found(&e) => Ok(Membership::default()),
            Err(e) => Err(e.into()),
        }
    }

    /// Writes the whole record, then reads it back and checks it.
    pub fn save(&self, d: &dyn Daemon) -> Result<()> {
        let value = json!({"v": 1, "members": self.members});
        config_set(d, CONFIG_PATH, &value)?;
        if Membership::load(d)?.members != self.members {
            return Err(GroupError::config(
                "the member list changed while it was saved",
            ));
        }
        Ok(())
    }

    /// Adds or renames a member, keeping the first `addedAtMs`. `true` when changed.
    pub fn add(&mut self, device_id: &str, name: &str, now_ms: u64) -> bool {
        if let Some(m) = self.members.iter_mut().find(|m| m.device_id == device_id) {
            if name.is_empty() || m.name == name {
                return false;
            }
            m.name = name.to_owned();
            return true;
        }
        self.members.push(Member {
            device_id: device_id.to_owned(),
            name: name.to_owned(),
            added_at_ms: now_ms,
        });
        self.members.sort_by(|a, b| a.device_id.cmp(&b.device_id));
        true
    }

    /// `true` when it was a member.
    pub fn remove(&mut self, device_id: &str) -> bool {
        let before = self.members.len();
        self.members.retain(|m| m.device_id != device_id);
        self.members.len() != before
    }

    pub fn contains(&self, device_id: &str) -> bool {
        self.members.iter().any(|m| m.device_id == device_id)
    }

    pub fn ids(&self) -> Vec<String> {
        self.members.iter().map(|m| m.device_id.clone()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_keeps_first_time_and_renames() {
        let mut m = Membership::default();
        assert!(m.add("DEVB-BBBB", "", 5));
        assert!(m.add("DEVA-AAAA", "A", 6));
        assert!(!m.add("DEVB-BBBB", "", 9));
        assert!(m.add("DEVB-BBBB", "Laptop", 9));
        assert_eq!(m.ids(), ["DEVA-AAAA", "DEVB-BBBB"]);
        assert_eq!(m.members[1].added_at_ms, 5);
        assert_eq!(m.members[1].name, "Laptop");
        assert!(m.remove("DEVA-AAAA") && !m.remove("DEVA-AAAA"));
        assert!(!m.contains("DEVA-AAAA") && m.contains("DEVB-BBBB"));
    }

    #[test]
    fn record_shapes() {
        assert_eq!(from_value(Value::Null).unwrap(), Membership::default());
        assert!(from_value(json!({"v":2})).is_err());
        let m = from_value(json!({"v":1,"members":[{"deviceId":"DEVA-AAAA"},
            {"deviceId":"../evil"},{"deviceId":"lower"}]}))
        .unwrap();
        assert_eq!(m.members[0].name, "");
        assert_eq!((m.members.len(), m.skipped), (1, 2));
    }
}
