//! A full host queue must not lose state: transportIds, statusChanged and peerSeen are sent
//! again from the latest state once there is room.

mod support;

use lapis_p2p_friends::service::{Notification, Status};
use support::rig::*;
use support::*;

/// Drains the host a notification at a time (it keeps the queue full) while time passes.
async fn drain_slowly(rig: &mut Rig, rounds: u32) -> Vec<Notification> {
    let mut all = Vec::new();
    for _ in 0..rounds {
        all.extend(rig.drain());
        advance(1).await;
    }
    all.extend(rig.drain());
    all
}

fn status_of(notes: &[Notification]) -> Vec<Status> {
    notes
        .iter()
        .filter_map(|n| match n {
            Notification::StatusChanged(s) => Some(s.clone()),
            _ => None,
        })
        .collect()
}

#[tokio::test(start_paused = true)]
async fn a_full_host_queue_loses_neither_transport_ids_nor_status_nor_peer_seen() {
    let mut rig = Rig::with_queue(1);
    rig.service.start();
    settle().await;
    // Nothing was drained: one notification fits, the rest found no room.
    advance(3).await;
    let notes = drain_slowly(&mut rig, 12).await;
    let ids = notes
        .iter()
        .filter(|n| matches!(n, Notification::TransportIds(_)))
        .count();
    assert_eq!(ids, 1, "announced exactly once: {notes:?}");
    assert_eq!(status_of(&notes).last(), Some(&rig.service.status()));
    let own = rig.own.id().as_str().to_owned();
    assert!(
        Rig::seen(&notes)
            .iter()
            .any(|(id, online, _)| *id == own && *online),
        "the own device was reported: {notes:?}"
    );
    assert!(rig.log_lines().iter().any(|l| l.contains("not keeping up")));
}

#[tokio::test(start_paused = true)]
async fn a_peer_state_that_found_no_room_is_reported_later() {
    let mut rig = Rig::with_queue(1);
    rig.service.start();
    settle().await;
    drain_slowly(&mut rig, 12).await;
    // The host is idle now. Fill its queue, then change a peer.
    rig.net.set_online(&rig.own, false);
    settle().await;
    rig.net.set_online(&rig.own, true);
    settle().await;
    rig.net.set_online(&rig.own, false);
    settle().await;
    let notes = drain_slowly(&mut rig, 12).await;
    let own = rig.own.id().as_str().to_owned();
    let last = Rig::seen(&notes)
        .into_iter()
        .rfind(|(id, _, _)| *id == own)
        .expect("a peerSeen for the own device");
    assert!(
        !last.1,
        "the latest state (offline) is what core ends up with"
    );
}

/// The re-send is due a fixed second after the notification found no room. Steady peer
/// traffic (an event every 400 ms) must not push it back: a timer reset by every event would
/// never fire while the traffic lasts.
#[tokio::test(start_paused = true)]
async fn steady_traffic_does_not_postpone_the_state_resend() {
    let mut rig = Rig::with_queue(1);
    rig.service.start();
    settle().await;
    // The queue held one notification; the others found no room, so a re-send is pending.
    let mut notes = rig.drain();
    let mut online = false;
    let mut resent_at_ms = None;
    for tick in 1..=7u64 {
        tokio::time::advance(std::time::Duration::from_millis(400)).await;
        settle().await;
        online = !online;
        rig.net.set_online(&rig.own, online);
        settle().await;
        let got = rig.drain();
        if resent_at_ms.is_none() && !status_of(&got).is_empty() {
            resent_at_ms = Some(tick * 400);
        }
        notes.extend(got);
    }
    let at = resent_at_ms.expect("the status was re-sent while the traffic went on");
    assert!(at <= 1200, "the re-send came at {at} ms, due at 1000 ms");
    assert_eq!(status_of(&notes).last(), Some(&rig.service.status()));
}
