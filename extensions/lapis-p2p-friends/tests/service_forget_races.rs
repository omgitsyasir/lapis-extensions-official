//! `friend.forgetPeer` against edits that land between the role check and the removal, and
//! against other callers. `removal_calls` is (role snapshots read, removals tried): it shows
//! that a removal was refused as stale and the role read again.

mod support;

use lapis_p2p_friends::channel::{AppChannel, Pairing, Role};
use lapis_p2p_friends::contract::pair::PairAcceptParams;
use lapis_p2p_friends::fake::RaceEdit;
use lapis_p2p_friends::service::MAX_CAS_ATTEMPTS;
use support::rig::*;
use support::*;

/// The role `me` grants `friend`, read from the daemon.
async fn friend_role(rig: &Rig) -> Option<Role> {
    let peers = rig.me.peers().await.unwrap();
    peers
        .into_iter()
        .find(|p| &p.device_id == rig.friend.id())
        .map(|p| p.role)
}

/// The friend's role becomes `role` after it was read as `restricted`.
async fn a_raised_role_is_not_removed(role: Role) {
    let rig = Rig::started().await;
    rig.net
        .race_next_remove(&rig.me, &rig.friend, RaceEdit::SetRole(role.clone()));
    let result = rig.service.forget_peer(forget(&rig.friend)).await.unwrap();
    assert!(!result.removed);
    assert_eq!(friend_role(&rig).await, Some(role));
    // One removal, refused; the second look finds the new role.
    assert_eq!(rig.spy.removal_calls(), (2, 1));
}

#[tokio::test(start_paused = true)]
async fn a_role_raised_to_full_between_check_and_remove_is_not_removed() {
    a_raised_role_is_not_removed(Role::full()).await;
}

#[tokio::test(start_paused = true)]
async fn a_role_raised_to_admin_between_check_and_remove_is_not_removed() {
    a_raised_role_is_not_removed(Role::admin()).await;
}

#[tokio::test(start_paused = true)]
async fn a_role_renamed_to_an_unknown_one_between_check_and_remove_is_not_removed() {
    a_raised_role_is_not_removed(Role::new("something-else")).await;
}

#[tokio::test(start_paused = true)]
async fn an_unrelated_config_edit_between_check_and_remove_retries_and_removes() {
    let rig = Rig::started().await;
    let other = pid("OTHER-0005");
    rig.net
        .race_next_remove(&rig.me, &rig.friend, RaceEdit::AddPeer(other.clone()));
    let result = rig.service.forget_peer(forget(&rig.friend)).await.unwrap();
    assert!(result.removed);
    assert_eq!(friend_role(&rig).await, None);
    assert_eq!(rig.spy.removal_calls(), (2, 2));
    let peers = rig.me.peers().await.unwrap();
    assert!(peers.iter().any(|p| p.device_id == other));
}

#[tokio::test(start_paused = true)]
async fn a_peer_unpaired_between_check_and_remove_answers_removed_false() {
    let rig = Rig::started().await;
    rig.net
        .race_next_remove(&rig.me, &rig.friend, RaceEdit::Unpair);
    let result = rig.service.forget_peer(forget(&rig.friend)).await.unwrap();
    assert!(!result.removed);
    assert_eq!(friend_role(&rig).await, None);
    // Stale first, then the second look finds nobody: no second removal.
    assert_eq!(rig.spy.removal_calls(), (2, 1));
}

#[tokio::test(start_paused = true)]
async fn three_stale_versions_in_a_row_give_up_with_removed_false() {
    let rig = Rig::started().await;
    for n in 0..MAX_CAS_ATTEMPTS {
        let other = pid(&format!("OTHER-000{n}"));
        rig.net
            .race_next_remove(&rig.me, &rig.friend, RaceEdit::AddPeer(other));
    }
    let result = rig.service.forget_peer(forget(&rig.friend)).await.unwrap();
    assert!(!result.removed);
    assert_eq!(friend_role(&rig).await, Some(Role::restricted()));
    assert_eq!(rig.spy.removal_calls(), (3, 3));
    let lines = rig.log_lines();
    assert!(lines.iter().any(|l| l.contains("kept changing")));
}

#[tokio::test(start_paused = true)]
async fn forget_waits_for_a_pair_accept_in_flight_and_then_sees_its_peer() {
    let rig = Rig::started().await;
    let code = rig.friend2.pair_start(600).await.unwrap();
    // The accept pairs, then stops while it reads the new peer's state.
    let release = rig.spy.hold_peers();
    let service = rig.service.clone();
    let accept = tokio::spawn(async move {
        service
            .pair_accept(PairAcceptParams { pairing: code })
            .await
    });
    settle().await;
    let service = rig.service.clone();
    let params = forget(&rig.friend2);
    let forgetting = tokio::spawn(async move { service.forget_peer(params).await });
    settle().await;
    assert!(!accept.is_finished() && !forgetting.is_finished());
    assert_eq!(rig.spy.removal_calls(), (0, 0));

    release.send(()).unwrap();
    accept.await.unwrap().unwrap();
    assert!(forgetting.await.unwrap().unwrap().removed);
    let peers = rig.me.peers().await.unwrap();
    assert!(peers.iter().all(|p| &p.device_id != rig.friend2.id()));
}

#[tokio::test(start_paused = true)]
async fn concurrent_forgets_of_one_peer_remove_it_once() {
    let rig = Rig::started().await;
    let (one, two) = tokio::join!(
        rig.service.forget_peer(forget(&rig.friend)),
        rig.service.forget_peer(forget(&rig.friend)),
    );
    let removed = [one.unwrap().removed, two.unwrap().removed];
    assert_eq!(removed.iter().filter(|r| **r).count(), 1);
    // The second one looks only after the first is done, so it never tries to remove.
    assert_eq!(rig.spy.removal_calls(), (2, 1));
    assert_eq!(friend_role(&rig).await, None);
}
