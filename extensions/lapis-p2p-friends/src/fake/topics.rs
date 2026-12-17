//! A node's topic registry: roles, allow list by device id, allow all trusted.

use std::collections::{BTreeMap, BTreeSet};

use crate::channel::{PeerId, Role, TopicSpec};

#[derive(Default, Clone)]
struct Rule {
    roles: BTreeSet<Role>,
    allow: BTreeSet<PeerId>,
    all_trusted: bool,
}

#[derive(Default)]
pub struct Topics {
    rules: BTreeMap<String, Rule>,
}

impl Topics {
    /// The typed helper (`v1.app.topics.set`): replaces the whole entry of one topic (an allow
    /// list or `allowAllTrusted` set earlier is gone), idempotent, other topics untouched.
    pub fn set(&mut self, spec: &TopicSpec) {
        let rule = Rule {
            roles: spec.roles.iter().cloned().collect(),
            ..Rule::default()
        };
        self.rules.insert(spec.topic.clone(), rule);
    }

    pub fn remove(&mut self, topic: &str) {
        self.rules.remove(topic);
    }

    pub fn list(&self) -> Vec<TopicSpec> {
        self.rules
            .iter()
            .map(|(topic, rule)| TopicSpec {
                topic: topic.clone(),
                roles: rule.roles.iter().cloned().collect(),
            })
            .collect()
    }

    /// Adds device ids to the allow list of a topic (creating the topic).
    pub fn allow_peers(&mut self, topic: &str, peers: &[PeerId]) {
        let rule = self.rules.entry(topic.to_owned()).or_default();
        rule.allow.extend(peers.iter().cloned());
    }

    /// Allows every trusted peer on a topic (creating the topic): every paired peer, whatever
    /// its role. An unpaired peer has no role and is never trusted.
    pub fn allow_all_trusted(&mut self, topic: &str) {
        self.rules.entry(topic.to_owned()).or_default().all_trusted = true;
    }

    /// Whether `peer` may deliver to `topic`. `role` is the role this node grants the peer now,
    /// `None` for a peer that is not (or no longer) paired: such a peer is never allowed.
    pub fn allows(&self, topic: &str, peer: &PeerId, role: Option<&Role>) -> bool {
        let (Some(rule), Some(role)) = (self.rules.get(topic), role) else {
            return false;
        };
        rule.roles.contains(role) || rule.allow.contains(peer) || rule.all_trusted
    }
}
