//! P8: every contract fixture, replayed through the wire against the fake network (the setup
//! of each file is in `support/setup.rs`).

mod support;

use lapis_p2p_friends::contract::names::{ALL_METHODS, ALL_NOTIFICATIONS_OUT};
use serde_json::Value;
use support::fixture::*;

#[tokio::test(start_paused = true)]
async fn replays_every_contract_fixture() {
    let files = names(&dir());
    assert!(!files.is_empty());
    for name in files {
        let fixture = load(&dir().join(&name));
        println!("replaying {name}");
        replay_friend(&name, &fixture).await;
    }
}

fn mentioned(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            if let Some(Value::String(m)) = map.get("method") {
                out.push(m.clone());
            }
            map.values().for_each(|v| mentioned(v, out));
        }
        Value::Array(items) => items.iter().for_each(|v| mentioned(v, out)),
        _ => {}
    }
}

#[test]
fn the_fixtures_cover_every_method_and_notification_of_the_contract() {
    let mut used = Vec::new();
    for name in names(&dir()) {
        mentioned(&load(&dir().join(name)), &mut used);
    }
    for name in ALL_METHODS.iter().chain(ALL_NOTIFICATIONS_OUT.iter()) {
        assert!(used.iter().any(|u| u == name), "no fixture for {name}");
    }
}

#[tokio::test(start_paused = true)]
async fn the_vendored_core_initialize_service_fixture_is_answered() {
    for name in [
        "initialize/service.json",
        "initialize/service-language.json",
        "shutdown/ok.json",
    ] {
        let fixture = load(&core_dir().join(name));
        replay(&fixture, false).await;
    }
}
