//! The `lapis-p2p-friends` sidecar: serves the Service protocol v1 on stdin and stdout until
//! `shutdown` or the end of stdin. Diagnostics go to stderr and never carry host params,
//! message bytes or peer names.

#![cfg_attr(
    not(test),
    deny(clippy::print_stdout, clippy::unwrap_used, clippy::expect_used)
)]

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use lapis_p2p::daemon::events::open_address;
use lapis_p2p::daemon::{RpcError, SystemConnector};
use lapis_p2p_friends::config::daemon_address;
use lapis_p2p_friends::daemon::{DaemonChannel, Opened, Opener, EVENT_TYPES};
use lapis_p2p_friends::{serve, WireDeps};

/// How long one daemon call may take.
const DAEMON_TIMEOUT: Duration = Duration::from_secs(10);

fn log_line(line: &str) {
    eprintln!("lapis-p2p-friends: {line}");
}

/// The opener for `address`, or one that always fails when there is none (the service never
/// calls it then: it reports `p2p.daemon-not-configured`).
fn opener(address: Result<String, String>) -> (Opener, Option<String>) {
    match address {
        Ok(address) => {
            let opener: Opener = Box::new(move || {
                let (client, events, local_id) =
                    open_address(&address, &SystemConnector, &EVENT_TYPES, DAEMON_TIMEOUT)?;
                Ok(Opened {
                    daemon: Arc::new(client),
                    events,
                    local_id,
                })
            });
            (opener, None)
        }
        Err(why) => {
            let never: Opener =
                Box::new(|| Err(RpcError::Unavailable("no daemon address".to_owned())));
            (never, Some(why))
        }
    }
}

fn main() -> ExitCode {
    match std::env::var("LAPIS_EXTENSION_KIND") {
        Ok(kind) if kind == "Service" => {}
        Ok(_) => {
            log_line("LAPIS_EXTENSION_KIND is not Service; serving the Service protocol anyway")
        }
        Err(_) => log_line("LAPIS_EXTENSION_KIND is not set; serving the Service protocol"),
    }
    let state_dir = std::env::var_os("LAPIS_EXTENSION_DATA_DIR")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute());
    if state_dir.is_none() {
        log_line("LAPIS_EXTENSION_DATA_DIR is not an absolute path; nothing is kept on disk");
    }
    let config = std::env::var_os("LAPIS_EXTENSION_CONFIG").map(PathBuf::from);
    let (opener, not_configured) = opener(daemon_address(config.as_deref()));
    let channel = DaemonChannel::new(opener);
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            log_line(&format!("cannot start the async runtime: {e}"));
            return ExitCode::FAILURE;
        }
    };
    let deps = WireDeps {
        pairing: channel.clone(),
        channel,
        log: Arc::new(log_line),
        not_configured,
        state_dir,
    };
    let result = runtime.block_on(serve(tokio::io::stdin(), tokio::io::stdout(), deps));
    // The stdin reader thread may still be blocked in a read: do not wait for it.
    runtime.shutdown_timeout(Duration::from_secs(2));
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            log_line(&format!("stopped: {e}"));
            ExitCode::FAILURE
        }
    }
}
