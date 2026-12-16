//! Live smoke test against the real Discord client. Ignored by default, so `just verify`
//! never runs it. Run it with Discord open:
//!
//! `LAPIS_DISCORD_APP_ID=<your application id> cargo test -p lapis-discord --test live_discord -- --ignored --nocapture`

use std::time::Duration;

use lapis_discord::ipc::endpoint;
use lapis_discord::{Activity, IpcClient};

#[tokio::test]
#[ignore = "needs a running Discord client and LAPIS_DISCORD_APP_ID"]
async fn sets_and_clears_an_activity_on_the_real_discord() {
    let Some(app_id) = std::env::var("LAPIS_DISCORD_APP_ID")
        .ok()
        .filter(|v| !v.trim().is_empty())
    else {
        eprintln!("skipped: set LAPIS_DISCORD_APP_ID to a Discord application id");
        return;
    };
    let stream = endpoint::connect().await.expect("Discord IPC endpoint");
    let mut client = IpcClient::handshake(stream, app_id.trim())
        .await
        .expect("handshake");
    let activity = Activity {
        name: Some("Lapis smoke test".to_owned()),
        details: Some("Testing lapis-discord".to_owned()),
        ..Activity::default()
    };
    let pid = std::process::id();
    client
        .set_activity(pid, Some(&activity))
        .await
        .expect("SET_ACTIVITY");
    tokio::time::sleep(Duration::from_secs(5)).await;
    client.clear_activity(pid).await.expect("clear");
    client.close().await;
}
