//! The `lapis-discord` sidecar: serves the Service protocol v1 on stdin and stdout until
//! `shutdown` or the end of stdin. Diagnostics go to stderr; host params, settings values,
//! titles, rich-presence text and artwork URLs are never printed.

#![cfg_attr(
    not(test),
    deny(clippy::print_stdout, clippy::unwrap_used, clippy::expect_used)
)]

use std::io::Read as _;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use lapis_discord::focus::system_probe;
use lapis_discord::{serve, Deps, RealConnector, SystemClock};
use serde_json::{Map, Value};

/// The largest config file read.
const MAX_CONFIG: u64 = 1024 * 1024;

fn log_line(line: &str) {
    eprintln!("lapis-discord: {line}");
}

/// The extension config (the defaults for all games); missing, unreadable, over 1 MiB or not
/// an object gives `{}`.
fn read_config() -> Map<String, Value> {
    let Some(path) = std::env::var_os("LAPIS_EXTENSION_CONFIG") else {
        return Map::new();
    };
    let mut text = Vec::new();
    let read = std::fs::File::open(&path)
        .and_then(|file| file.take(MAX_CONFIG + 1).read_to_end(&mut text));
    if read.is_err() || text.len() as u64 > MAX_CONFIG {
        log_line("the config file is missing, unreadable or over 1 MiB; using the defaults");
        return Map::new();
    }
    match serde_json::from_slice::<Value>(&text) {
        Ok(Value::Object(map)) => map,
        _ => {
            log_line("the config file is not a JSON object; using the defaults");
            Map::new()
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
    let config = read_config();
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
    let deps = Deps {
        connector: RealConnector,
        probe: system_probe(),
        clock: Arc::new(SystemClock),
        log: Arc::new(log_line),
        detect_discord: Arc::new(lapis_discord::ipc::endpoint::detect_local_discord),
        config,
        pid: std::process::id(),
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
