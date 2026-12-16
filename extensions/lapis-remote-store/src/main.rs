//! The `lapis-remote-store` sidecar: serves the Remote protocol v1 on stdin and stdout until
//! `shutdown` or the end of stdin. Diagnostics go to stderr; secrets, passphrases and host
//! params are never printed.

#![cfg_attr(
    not(test),
    deny(clippy::print_stdout, clippy::unwrap_used, clippy::expect_used)
)]

use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use lapis_remote_store::oauth::token::ReqwestPost;
use lapis_remote_store::{serve, Deps, KdfParams, KeychainSecretStore};

fn log_line(line: &str) {
    eprintln!("lapis-remote-store: {line}");
}

fn main() -> ExitCode {
    match std::env::var("LAPIS_EXTENSION_KIND") {
        Ok(kind) if kind == "Remote" => {}
        Ok(_) => log_line("LAPIS_EXTENSION_KIND is not Remote; serving the Remote protocol anyway"),
        Err(_) => log_line("LAPIS_EXTENSION_KIND is not set; serving the Remote protocol"),
    }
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
    let http = match ReqwestPost::new() {
        Ok(http) => http,
        Err(e) => {
            log_line(&format!("cannot build the HTTP client: {}", e.message));
            return ExitCode::FAILURE;
        }
    };
    let deps = Deps {
        secrets: Arc::new(KeychainSecretStore),
        http: Arc::new(http),
        kdf: KdfParams::default(),
        authorize_timeout: Duration::from_secs(600),
        log: Arc::new(log_line),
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
