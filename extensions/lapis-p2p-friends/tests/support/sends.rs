//! Helpers of the `friend.send` tests.
#![allow(dead_code)]

use lapis_p2p_friends::contract::send::SendResult;
use lapis_p2p_friends::contract::wrapper::decode;
use lapis_p2p_friends::contract::TransportState;

use super::rig::Rig;
use super::{drain, messages, Events};

pub fn states(result: &SendResult) -> Vec<TransportState> {
    result.results.iter().map(|r| r.state).collect()
}

/// Both friends listening, `friend2` paired.
pub async fn two_friends() -> (Rig, Events, Events) {
    let rig = Rig::started().await;
    rig.net.pair(&rig.me, &rig.friend2);
    let one = rig.listen(&rig.friend).await;
    let two = rig.listen(&rig.friend2).await;
    (rig, one, two)
}

pub fn bodies(rx: &mut Events) -> Vec<Vec<u8>> {
    messages(&drain(rx))
        .iter()
        .map(|m| decode(&m.data).expect("wrapper"))
        .collect()
}
