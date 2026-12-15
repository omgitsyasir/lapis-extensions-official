//! Invite pairing, promotion and removal of devices.

mod support;

use lapis_p2p::daemon::api;
use lapis_p2p::group::{GroupErrorCode, CONFIG_PATH};
use serde_json::json;
use support::group_world::{test_limits, World, IDS};

const A: &str = IDS[0];
const B: &str = IDS[1];

#[test]
fn invite_flow_makes_both_sides_full_members() {
    let mut w = World::bare(2, test_limits());
    let invite = w.store(0).invite(Some(600)).unwrap();
    let member = w.store(1).accept_invite(&invite.uri, Some("Desk")).unwrap();
    assert_eq!(
        (member.device_id.as_str(), member.name.as_str()),
        (A, "Desk")
    );
    w.store(0).pass().unwrap();

    for (me, other) in [(0, B), (1, A)] {
        let peers = api::peers_list(&w.devs[me].node).unwrap();
        let p = peers.iter().find(|p| p.device_id == other).unwrap();
        assert_eq!(p.role, "full", "device {me}");
        let members = w.store(me).members();
        assert_eq!(members.len(), 1);
        assert_eq!(members[0].device_id, other);
    }
    let raw = api::config_get(&w.devs[0].node, Some(CONFIG_PATH)).unwrap();
    assert_eq!(raw["v"], 1);
    assert_eq!(raw["members"][0]["deviceId"], B);
    assert!(raw["members"][0]["addedAtMs"].as_u64().unwrap() > 0);
    assert!(raw["members"][0].get("name").is_some());
    // The share was registered once, with no allow list.
    let shares = w.mesh.config(A)["shares"].clone();
    assert_eq!(shares.as_array().unwrap().len(), 1);
    assert_eq!(shares[0]["allow"], json!([]));
}

#[test]
fn cancel_invite_sends_pair_cancel() {
    let mut w = World::bare(1, test_limits());
    let invite = w.store(0).invite(None).unwrap();
    w.store(0).cancel_invite(&invite.session_id).unwrap();
    assert_eq!(
        w.mesh.calls_of(A, "v1.pair.cancel"),
        [json!({"sessionId": invite.session_id})]
    );
    assert_eq!(
        w.mesh.calls_of(A, "v1.pair.start"),
        [json!({"mode":"invite"})]
    );
}

#[test]
fn promote_is_idempotent() {
    let mut w = World::bare(2, test_limits());
    w.mesh.trust(A, B, "restricted");
    let first = w.store(0).promote(B, Some("Laptop")).unwrap();
    let again = w.store(0).promote(B, Some("Laptop")).unwrap();
    assert_eq!(first, again);
    assert_eq!(w.store(0).members().len(), 1);
    let sets = w.mesh.calls_of(A, "v1.config.set");
    let membership_sets = sets.iter().filter(|p| p["path"] == CONFIG_PATH).count();
    assert_eq!(membership_sets, 1, "the second promote writes nothing");
    assert_eq!(
        w.store(0).promote("not valid", None).unwrap_err().code,
        GroupErrorCode::BadRequest
    );
}

#[test]
fn remove_device_unpairs_forgets_and_cancels_pulls() {
    let mut w = World::new(2, test_limits());
    w.mesh.hold_pulls(A, true);
    w.store(0).push_ops("b1", b"one").unwrap();
    w.store(1).pass().unwrap(); // reads the hint, starts the head pull (held)
    let peer_dir = w.data(1).join("group").join("peers").join(A);
    assert!(peer_dir.exists());
    let pending = w.store(1).status().peers[0].pending_pulls;
    assert_eq!(pending, 1);

    w.store(1).remove_device(A).unwrap();
    assert_eq!(
        w.mesh.calls_of(B, "v1.peers.remove"),
        [json!({"deviceId": A})]
    );
    assert_eq!(w.mesh.calls_of(B, "v1.transfer.cancel").len(), 1);
    assert!(w.store(1).members().is_empty());
    let raw = api::config_get(&w.devs[1].node, Some(CONFIG_PATH)).unwrap();
    assert_eq!(raw["members"], json!([]));
    assert!(!peer_dir.exists());
    assert_eq!(
        w.store(1).remove_device(A).unwrap_err().code,
        GroupErrorCode::NotMember
    );
}

#[test]
fn non_member_hints_are_left_alone() {
    let mut w = World::new(2, test_limits());
    let stray = w.recv(1).join("lapis-sync-DEVC-CCCC-7.json");
    std::fs::create_dir_all(w.recv(1)).unwrap();
    std::fs::write(&stray, br#"{"v":1,"deviceId":"DEVC-CCCC","seq":7}"#).unwrap();
    let report = w.store(1).pass().unwrap();
    assert_eq!(report.hints_seen, 0);
    assert!(stray.exists());
    assert!(w.mesh.pull_log(B).is_empty());
}

#[test]
fn invalid_member_ids_are_skipped_with_a_note() {
    let mut w = World::bare(1, test_limits());
    let record = json!({"v":1,"members":[{"deviceId":"DEVB-BBBB"},{"deviceId":"../../evil"}]});
    api::config_set(&w.devs[0].node, CONFIG_PATH, &record).unwrap();
    w.reopen(0);
    let ids: Vec<String> = w
        .store(0)
        .members()
        .into_iter()
        .map(|m| m.device_id)
        .collect();
    assert_eq!(ids, [B]);
    let st = w.store(0).status();
    assert!(
        st.notes.iter().any(|n| n.contains("skipped")),
        "{:?}",
        st.notes
    );
    assert!(!w.data(0).join("group/peers/../../evil").exists());
}
