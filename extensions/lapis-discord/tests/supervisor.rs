//! The reconnecting supervisor against a fake Discord, in paused time.

mod support;

use std::time::Duration;

use lapis_discord::ipc::Backoff;
use lapis_discord::presence::activity::DISPLAY_DETAILS;
use lapis_discord::presence::Assets;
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
    let issue = sup.issue().borrow().clone();
    assert_eq!(
        issue.as_ref().map(|i| i.code),
        Some(lapis_discord::ErrorCode::Rejected)
    );
    assert!(issue.is_some_and(|i| !i.message.is_empty()));
}

#[tokio::test(start_paused = true)]
async fn an_accepted_activity_clears_a_rejection_issue() {
    let fake = Fake::default();
    fake.set_up(true);
    fake.world.lock().unwrap().reject = true;
    let sup = Supervisor::spawn(fake.clone(), 99);
    sup.set(Some(plan(APP, "Bad")));
    until(|| !sup.issue().borrow().is_none()).await;
    fake.world.lock().unwrap().reject = false;
    sup.set(Some(plan(APP, "Good")));
    until(|| sup.issue().borrow().is_none()).await;
    assert_eq!(fake.activities().len(), 2);
    assert_eq!(details(&fake.activities()[1].1), Some("Good"));
    assert_eq!(
        *sup.state().borrow(),
        LinkState::Connected {
            application_id: APP.to_owned()
        }
    );
}

#[tokio::test(start_paused = true)]
async fn connect_failures_surface_an_issue_and_clear_on_connect() {
    let fake = Fake::default();
    let sup = Supervisor::spawn(fake.clone(), 99);
    sup.set(Some(plan(APP, "One")));
    until(|| !sup.issue().borrow().is_none()).await;
    let issue = sup.issue().borrow().clone();
    assert_eq!(
        issue.as_ref().map(|i| i.code),
        Some(lapis_discord::ErrorCode::NotRunning)
    );
    fake.set_up(true);
    until(|| sup.issue().borrow().is_none()).await;
    until(|| fake.activities().len() == 1).await;
    assert!(fake.attempts() >= 2);
}

#[tokio::test(start_paused = true)]
async fn rejected_extended_fields_retry_with_standard_rpc_fallback() {
    let fake = Fake::default();
    fake.set_up(true);
    fake.world.lock().unwrap().reject_extended = true;
    let sup = Supervisor::spawn(fake.clone(), 99);
    sup.set(Some(PresencePlan {
        application_id: APP.to_owned(),
        activity: Activity {
            name: Some("Hollow Knight".to_owned()),
            status_display_type: Some(DISPLAY_DETAILS),
            details: None,
            details_url: Some("https://store.steampowered.com/app/367520".to_owned()),
            state: Some("Exploring".to_owned()),
            state_url: Some("https://www.hollowknight.com".to_owned()),
            assets: Some(Assets {
                large_image: Some("https://cdn.example.com/cover.jpg".to_owned()),
                large_text: Some("Cover".to_owned()),
                large_url: Some("https://example.com/large".to_owned()),
                small_image: Some("https://cdn.example.com/icon.png".to_owned()),
                small_text: Some("Steam".to_owned()),
                small_url: Some("https://example.com/small".to_owned()),
            }),
            ..Activity::default()
        },
    }));
    until(|| fake.activities().len() == 2).await;
    tokio::time::sleep(Duration::from_secs(60)).await;
    let sent = fake.activities();
    assert_eq!(sent.len(), 2);
    assert_eq!(fake.attempts(), 1);
    assert_eq!(
        *sup.state().borrow(),
        LinkState::Connected {
            application_id: APP.to_owned()
        }
    );
    assert_eq!(sent[0].1["name"], "Hollow Knight");
    let fallback = &sent[1].1;
    assert!(fallback.get("name").is_none());
    assert!(fallback.get("status_display_type").is_none());
    assert!(fallback.get("details_url").is_none());
    assert!(fallback.get("state_url").is_none());
    assert!(fallback["assets"].get("large_url").is_none());
    assert!(fallback["assets"].get("small_url").is_none());
    assert_eq!(fallback["details"], "Hollow Knight");
    assert_eq!(fallback["state"], "Exploring");
    assert_eq!(
        fallback["assets"]["large_image"],
        "https://cdn.example.com/cover.jpg"
    );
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
