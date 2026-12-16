//! The `lapis-p2p-sync` sidecar: serves the Remote protocol v1 on stdin and stdout until
//! `shutdown` or the end of stdin. Diagnostics go to stderr; params and op text are never
//! printed.

#![cfg_attr(
    not(test),
    deny(clippy::print_stdout, clippy::unwrap_used, clippy::expect_used)
)]

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use lapis_p2p::daemon::events::open_address;
use lapis_p2p::daemon::{Daemon, SystemConnector};
use lapis_p2p::group::{DaemonSource, GroupRemote, Limits, Opener, RemoteTiming, EVENT_TYPES};
use lapis_p2p::SystemClock;
use lapis_p2p_sync::config::daemon_address;
use lapis_p2p_sync::wire::frame::spawn_reader;
use lapis_p2p_sync::{serve, P2pBackend};

/// How long one daemon call may take.
const DAEMON_TIMEOUT: Duration = Duration::from_secs(10);

fn log_line(line: &str) {
    eprintln!("lapis-p2p-sync: {line}");
}

fn source(config: Option<PathBuf>) -> DaemonSource {
    match daemon_address(config.as_deref()) {
        Ok(address) => {
            let opener: Opener = Box::new(move || {
                let (client, events, id) =
                    open_address(&address, &SystemConnector, &EVENT_TYPES, DAEMON_TIMEOUT)?;
                let daemon: Box<dyn Daemon + Send> = Box::new(client);
                Ok((daemon, events, id))
            });
            DaemonSource::Configured(opener)
        }
        Err(why) => {
            log_line(&why);
            DaemonSource::NotConfigured(why)
        }
    }
}

fn main() -> ExitCode {
    match std::env::var("LAPIS_EXTENSION_KIND") {
        Ok(kind) if kind == "Remote" => {}
        Ok(_) => log_line("LAPIS_EXTENSION_KIND is not Remote; serving the Remote protocol anyway"),
        Err(_) => log_line("LAPIS_EXTENSION_KIND is not set; serving the Remote protocol"),
    }
    let data_dir = match std::env::var("LAPIS_EXTENSION_DATA_DIR").map(PathBuf::from) {
        Ok(dir) if dir.is_absolute() => dir,
        _ => {
            log_line("LAPIS_EXTENSION_DATA_DIR is not an absolute path");
            return ExitCode::FAILURE;
        }
    };
    let config = std::env::var("LAPIS_EXTENSION_CONFIG")
        .ok()
        .map(PathBuf::from);
    let limits = Limits {
        max_batch_bytes: 6 * 1024 * 1024,
        ..Limits::default()
    };
    let remote = GroupRemote::new(
        data_dir,
        source(config),
        Arc::new(SystemClock::new()),
        RemoteTiming::default(),
        limits,
    );
    let mut backend = P2pBackend::new(remote);
    let input = spawn_reader(std::io::BufReader::new(std::io::stdin()));
    let mut out = std::io::stdout().lock();
    match serve(&input, &mut out, &mut backend, Arc::new(log_line)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            log_line(&format!("stopped: {e}"));
            ExitCode::FAILURE
        }
    }
}
