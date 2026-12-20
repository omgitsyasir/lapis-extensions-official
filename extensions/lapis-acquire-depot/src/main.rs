//! The `lapis-acquire-depot` sidecar: one `acquire` request on stdin, notifications and one
//! response on stdout, an optional `cancel` notification while it runs. Diagnostics never
//! include depot keys, tokens, passwords or config values.

#![cfg_attr(
    not(test),
    deny(clippy::print_stdout, clippy::unwrap_used, clippy::expect_used)
)]

use std::io::{self, BufRead, BufReader, Read};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use lapis_acquire_depot::config::Config;
use lapis_acquire_depot::wire::Wire;
use serde_json::Value;
use tokio::sync::watch;

/// The longest first request line read.
const MAX_REQUEST: u64 = 4 * 1024 * 1024;
/// Idle keepalive interval so the host's watchdog never fires on long downloads.
const KEEPALIVE: Duration = Duration::from_secs(30);

fn data_dir_from_env() -> PathBuf {
    std::env::var_os("LAPIS_EXTENSION_DATA_DIR")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_default()
}

fn main() -> ExitCode {
    let mut stdin = BufReader::new(io::stdin());
    let mut request_line = Vec::new();
    if let Err(error) = (&mut stdin)
        .take(MAX_REQUEST)
        .read_until(b'\n', &mut request_line)
    {
        eprintln!("lapis-acquire-depot: could not read the request: {error}");
        return ExitCode::FAILURE;
    }

    let (cancel_tx, mut cancel_rx) = watch::channel(false);
    // The host sends at most one `cancel` notification; the end of stdin is not one.
    thread::spawn(move || {
        let mut line = Vec::new();
        loop {
            line.clear();
            match (&mut stdin).take(MAX_REQUEST).read_until(b'\n', &mut line) {
                Ok(0) | Err(_) => return,
                Ok(_) => {
                    if serde_json::from_slice::<Value>(&line).is_ok_and(|message| {
                        message.get("method").and_then(Value::as_str) == Some("cancel")
                    }) {
                        let _ = cancel_tx.send(true);
                        return;
                    }
                }
            }
        }
    });

    let wire = Wire::stdout();
    let config = match Config::load_from_env(&data_dir_from_env()) {
        Ok(config) => config,
        Err(message) => {
            let id = parse_request_id(&request_line);
            wire.reply_error(
                &id,
                lapis_acquire_depot::wire::FAILED_RPC_CODE,
                &lapis_acquire_depot::error::DepotError::new(
                    "depot.missing-config",
                    message,
                    false,
                )
                .with_action("Check your Lapis Depot extension settings."),
            );
            return ExitCode::SUCCESS;
        }
    };

    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("lapis-acquire-depot: could not start the async runtime: {error}");
            return ExitCode::FAILURE;
        }
    };

    let done = Arc::new(AtomicBool::new(false));
    runtime.block_on(async {
        let keepalive_wire = wire.clone();
        let keepalive_done = Arc::clone(&done);
        let keepalive = tokio::spawn(async move {
            let mut ticker =
                tokio::time::interval_at(tokio::time::Instant::now() + KEEPALIVE, KEEPALIVE);
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                ticker.tick().await;
                if keepalive_done.load(Ordering::Relaxed) {
                    break;
                }
                keepalive_wire.log("still working…");
            }
        });
        lapis_acquire_depot::serve(&request_line, &config, &wire, &mut cancel_rx).await;
        done.store(true, Ordering::Relaxed);
        keepalive.abort();
    });
    // The stdin reader thread may still be blocked in a read: do not wait for it.
    runtime.shutdown_timeout(Duration::from_secs(2));
    ExitCode::SUCCESS
}

/// The JSON-RPC id of a parseable request, for error replies when config loading failed.
fn parse_request_id(line: &[u8]) -> Value {
    serde_json::from_slice::<Value>(line)
        .ok()
        .and_then(|value| value.get("id").cloned())
        .unwrap_or(Value::Null)
}
