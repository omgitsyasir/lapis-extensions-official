//! Logs and errors never carry the daemon's own error text (it may hold device names).

mod support;

use std::sync::atomic::Ordering;

use lapis_p2p_friends::channel::{ChannelError, PairError, Pairing};
use lapis_p2p_friends::contract::pair::PairAcceptParams;
use lapis_p2p_friends::error::ErrorCode;
use support::rig::*;
use support::*;

#[test]
fn display_of_daemon_errors_names_the_code_and_not_the_text() {
    let failed = ChannelError::Failed {
        code: -32000,
        message: "Alice's Desktop refused".to_owned(),
    };
    assert_eq!(failed.to_string(), "daemon error -32000");
    let pairing = PairError::Failed("Alice's Desktop is unknown".to_owned());
    assert_eq!(pairing.to_string(), "pairing failed");
}

#[tokio::test(start_paused = true)]
async fn a_failed_topic_registration_is_logged_without_the_daemons_text() {
    let rig = Rig::new();
    // The spy's refusal says "refused": stand-in for daemon text with a device name.
    rig.spy.fail_topics.store(1, Ordering::SeqCst);
    rig.service.start();
    settle().await;
    let lines = rig.log_lines();
    assert!(
        lines
            .iter()
            .any(|l| l.contains("registering the topics failed")),
        "{lines:?}"
    );
    assert!(lines.iter().all(|l| !l.contains("refused")), "{lines:?}");
}

#[tokio::test(start_paused = true)]
async fn a_pairing_the_daemon_fails_is_answered_without_the_daemons_text() {
    let rig = Rig::started().await;
    // The fake's own text for pairing with itself is "cannot pair with itself".
    let own = rig.me.pair_start(600).await.unwrap();
    let err = rig
        .service
        .pair_accept(PairAcceptParams { pairing: own })
        .await
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::PairFailed);
    assert!(!err.message.contains("itself"), "{}", err.message);
}
