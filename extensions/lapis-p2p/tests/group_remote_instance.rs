//! `GroupRemote` instances: binding, unknown ids, and `forget` (local state only).

mod support;

use lapis_p2p::group::{RemoteFailure, StatusKind};
use support::group_world::test_limits;
use support::remote_world::{batch, batch_id, RemoteWorld, RID};

const OTHER: &str = "3c1d0000-0000-4000-8000-000000000002";

#[test]
fn configure_binds_the_instance_and_other_ids_are_unknown() {
    let mut w = RemoteWorld::new(1, test_limits());
    assert_eq!(w.kind(0), StatusKind::Ok);
    let file = std::fs::read_to_string(w.devs[0].data.path().join("instance.json")).unwrap();
    assert_eq!(file, format!(r#"{{"v":1,"remoteId":"{RID}"}}"#));
    let unknown = Err(RemoteFailure::UnknownInstance);
    assert_eq!(w.remote(0).status(OTHER).map(|v| v.kind), unknown);
    assert_eq!(w.remote(0).test(OTHER), Err(RemoteFailure::UnknownInstance));
    assert_eq!(
        w.remote(0).push(OTHER, &batch_id(1), "[1]", 1),
        Err(RemoteFailure::UnknownInstance)
    );
    assert_eq!(
        w.remote(0).members(Some(OTHER)),
        Err(RemoteFailure::UnknownInstance)
    );
    assert_eq!(w.remote(0).test(RID), Ok((true, None)));
    // A forget of an unknown id changes nothing.
    w.remote(0).forget(OTHER);
    assert_eq!(w.kind(0), StatusKind::Ok);
}

#[test]
fn a_restart_keeps_the_bound_instance() {
    let w = RemoteWorld::new(1, test_limits());
    let data = w.devs[0].data.path().to_owned();
    let source = lapis_p2p::group::DaemonSource::NotConfigured("x".into());
    let mut again =
        lapis_p2p::group::GroupRemote::new(data, source, w.clock.clone(), w.timing, test_limits());
    again.initialize(None, &[RID.to_owned()]);
    assert_eq!(again.status(RID).unwrap().kind, StatusKind::NotConfigured);
}

#[test]
fn initialize_without_the_bound_id_forgets_local_state_only() {
    let mut w = RemoteWorld::new(2, test_limits());
    w.remote(0)
        .push(RID, &batch_id(1), &batch("a", 1), 1)
        .unwrap();
    w.remote(1)
        .push(RID, &batch_id(2), &batch("b", 1), 1)
        .unwrap();
    w.run(6);
    let peers = w.group(1).join("peers");
    assert!(peers.join(w.id(0)).exists());

    w.remote(1).initialize(None, &[]);
    assert!(!peers.exists(), "peers/ is deleted");
    assert!(!w.group(1).join("hints").exists());
    assert!(w.group(1).join("share/ops").exists(), "share/ is kept");
    assert!(w.group(1).join("outbox.json").exists());
    assert!(!w.devs[1].data.path().join("instance.json").exists());
    assert_eq!(
        w.remote(1).status(RID).map(|v| v.kind),
        Err(RemoteFailure::UnknownInstance)
    );

    // Re-added: seqs continue after the kept share.
    w.remote(1).configure(RID).unwrap();
    w.remote(1)
        .push(RID, &batch_id(3), &batch("b", 1), 1)
        .unwrap();
    let ops: Vec<String> = std::fs::read_dir(w.group(1).join("share/ops"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(ops.len(), 2);
    assert!(ops.iter().any(|n| n.starts_with("00000000000000000002-")));

    // Never unpaired, never re-registered: the only config write is the first share append.
    for id in [w.id(0).to_owned(), w.id(1).to_owned()] {
        assert!(w.mesh.calls_of(&id, "v1.peers.remove").is_empty());
        let sets = w.mesh.calls_of(&id, "v1.config.set");
        assert_eq!(sets.len(), 1, "{sets:?}");
        assert_eq!(sets[0]["path"], "shares.-");
    }
    let shares = w.mesh.config(w.id(1))["shares"].clone();
    assert_eq!(shares.as_array().unwrap().len(), 1);
}

#[test]
fn forget_while_offline_still_deletes_local_state() {
    let mut w = RemoteWorld::new(2, test_limits());
    w.remote(0)
        .push(RID, &batch_id(1), &batch("a", 1), 1)
        .unwrap();
    w.remote(1)
        .push(RID, &batch_id(2), &batch("b", 1), 1)
        .unwrap();
    w.run(6);
    assert!(w.group(1).join("peers").exists());
    // Simulate a restart with the daemon down, then forget.
    let data = w.devs[1].data.path().to_owned();
    let source = lapis_p2p::group::DaemonSource::NotConfigured("down".into());
    let mut offline =
        lapis_p2p::group::GroupRemote::new(data, source, w.clock.clone(), w.timing, test_limits());
    offline.initialize(None, &[RID.to_owned()]);
    offline.forget(RID);
    assert!(!w.group(1).join("peers").exists());
    assert!(w.group(1).join("outbox.json").exists());
    assert!(!w.devs[1].data.path().join("instance.json").exists());
}
