//! The reconnecting supervisor against a fake Discord, in paused time.

mod support;

use std::time::Duration;

use lapis_discord::ipc::Backoff;
use lapis_discord::{Activity, LinkState, PresencePlan, Supervisor};
use serde_json::Value;
use support::{until, Fake, APP, APP2};

fn plan(app: &str, details: &str) -> PresencePlan {
    PresencePlan {
        application_id: app.to_owned(),
        activity: Activity {
            details: Some(details.to_owned()),
            ..Activity::default()
        },
    }
}

fn details(activity: &Value) -> Option<&str> {
    activity["details"].as_str()
}

#[test]
fn backoff_sequence_caps_at_30_and_resets() {
    let mut backoff = Backoff::default();
    let secs: Vec<u64> = (0..8).map(|_| backoff.next_delay().as_secs()).collect();
    assert_eq!(secs, [1, 2, 4, 8, 16, 30, 30, 30]);
    backoff.reset();
    assert_eq!(backoff.next_delay(), Duration::from_secs(1));
}

#[tokio::test(start_paused = true)]
async fn connects_when_discord_starts_later_with_backoff() {
    let fake = Fake::default();
    let sup = Supervisor::spawn(fake.clone(), 99);
    sup.set(Some(plan(APP, "Exploring")));
    until(|| fake.attempts() >= 8).await;
    let gaps: Vec<u64> = {
        let w = fake.world.lock().unwrap();
        w.attempts
            .windows(2)
            .map(|p| (p[1].1 - p[0].1).as_secs())
            .collect()
    };
    assert_eq!(&gaps[..7], [1, 2, 4, 8, 16, 30, 30]);
    fake.set_up(true);
    until(|| !fake.activities().is_empty()).await;
    let sent = fake.activities();
    assert_eq!(sent[0].0, APP);
    assert_eq!(details(&sent[0].1), Some("Exploring"));
    assert_eq!(
        *sup.state().borrow(),
        LinkState::Connected {
            application_id: APP.to_owned()
        }
    );
}

#[tokio::test(start_paused = true)]
async fn updates_during_backoff_keep_the_spacing() {
    let fake = Fake::default();
    let sup = Supervisor::spawn(fake.clone(), 99);
    sup.set(Some(plan(APP, "0")));
    // An update every 250 ms while Discord stays closed.
    for i in 1..=280 {
        tokio::time::sleep(Duration::from_millis(250)).await;
        sup.set(Some(plan(APP, &i.to_string())));
    }
    let gaps: Vec<u64> = {
        let w = fake.world.lock().unwrap();
        w.attempts
            .windows(2)
            .map(|p| (p[1].1 - p[0].1).as_millis() as u64)
            .collect()
    };
    assert_eq!(gaps, [1000, 2000, 4000, 8000, 16000, 30000]);
    fake.set_up(true);
    until(|| !fake.activities().is_empty()).await;
    assert_eq!(details(&fake.activities()[0].1), Some("280"));
}

#[tokio::test(start_paused = true)]
async fn resends_the_last_activity_after_discord_restarts() {
    let fake = Fake::default();
    fake.set_up(true);
    let sup = Supervisor::spawn(fake.clone(), 99);
    sup.set(Some(plan(APP, "One")));
    until(|| fake.activities().len() == 1).await;
    fake.crash();
    until(|| *sup.state().borrow() == LinkState::Disconnected).await;
    sup.set(Some(plan(APP, "Two")));
    tokio::time::sleep(Duration::from_secs(5)).await;
    fake.set_up(true);
    until(|| fake.activities().len() == 2).await;
    assert_eq!(details(&fake.activities()[1].1), Some("Two"));
    assert_eq!(fake.world.lock().unwrap().handshakes.len(), 2);
}

#[tokio::test(start_paused = true)]
async fn updates_while_away_are_coalesced() {
    let fake = Fake::default();
    let sup = Supervisor::spawn(fake.clone(), 99);
    for text in ["A", "B", "C"] {
        sup.set(Some(plan(APP, text)));
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    fake.set_up(true);
    until(|| !fake.activities().is_empty()).await;
    tokio::time::sleep(Duration::from_secs(60)).await;
    let sent = fake.activities();
    assert_eq!(sent.len(), 1);
    assert_eq!(details(&sent[0].1), Some("C"));
}

#[tokio::test(start_paused = true)]
async fn an_application_id_change_reconnects() {
    let fake = Fake::default();
    fake.set_up(true);
    let sup = Supervisor::spawn(fake.clone(), 99);
    sup.set(Some(plan(APP, "One")));
    until(|| fake.activities().len() == 1).await;
    sup.set(Some(plan(APP2, "Two")));
    until(|| fake.activities().len() == 2).await;
    let w = fake.world.lock().unwrap();
    assert_eq!(w.handshakes, [APP, APP2]);
    assert_eq!(w.activities[1].0, APP2);
}

#[tokio::test(start_paused = true)]
async fn none_clears_while_connected_and_never_connects_while_away() {
    let fake = Fake::default();
    let sup = Supervisor::spawn(fake.clone(), 99);
    sup.set(None);
    tokio::time::sleep(Duration::from_secs(120)).await;
    assert_eq!(fake.attempts(), 0);

    fake.set_up(true);
    sup.set(Some(plan(APP, "One")));
    until(|| fake.activities().len() == 1).await;
    sup.set(None);
    until(|| fake.activities().len() == 2).await;
    assert!(fake.activities()[1].1.is_null());
    tokio::time::sleep(Duration::from_secs(60)).await;
    assert_eq!(fake.attempts(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_rejected_activity_keeps_the_session() {
    let fake = Fake::default();
    fake.set_up(true);
    fake.world.lock().unwrap().reject = true;
    let sup = Supervisor::spawn(fake.clone(), 99);
    sup.set(Some(plan(APP, "Bad")));
    until(|| fake.activities().len() == 1).await;
    tokio::time::sleep(Duration::from_secs(60)).await;
    assert_eq!(fake.activities().len(), 1);
    assert_eq!(fake.attempts(), 1);
}

#[tokio::test(start_paused = true)]
async fn shutdown_clears_the_activity() {
    let fake = Fake::default();
    fake.set_up(true);
    let sup = Supervisor::spawn(fake.clone(), 99);
    sup.set(Some(plan(APP, "One")));
    until(|| fake.activities().len() == 1).await;
    sup.shutdown().await;
    let sent = fake.activities();
    assert_eq!(sent.len(), 2);
    assert!(sent[1].1.is_null());
}
