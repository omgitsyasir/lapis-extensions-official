//! Steam depot acquisition (`acquisition:depot`): user-supplied manifest sources and keys,
//! PICS depot filtering, delta updates over an existing install, launch-action discovery, and
//! downloads through the native Rust `steam-depot-downloader-mod` engine (no .NET).
//!
//! No manifest sources ship with the extension: `manifest_url_templates` is empty by default
//! and users add their own endpoints in the extension settings.

#![cfg_attr(
    not(test),
    deny(clippy::print_stdout, clippy::unwrap_used, clippy::expect_used)
)]

pub mod actions;
pub mod archive;
pub mod bundle;
pub mod config;
pub mod delta;
pub mod download;
pub mod engine;
pub mod error;
pub mod fetch;
pub mod steaminfo;
pub mod wire;

use tokio::sync::watch;

use crate::config::Config;
use crate::error::DepotError;
use crate::wire::Wire;

/// Serves one `acquire` request line: parses it, runs the acquisition and writes exactly one
/// response line (notifications may precede it).
pub async fn serve(
    request_line: &[u8],
    config: &Config,
    wire: &Wire,
    cancel: &mut watch::Receiver<bool>,
) {
    let request = match wire::parse_request(request_line) {
        Ok(request) => request,
        Err(failure) => {
            wire.reply_error(&failure.id, failure.rpc_code, &failure.error);
            return;
        }
    };
    let client = match fetch::http_client() {
        Ok(client) => client,
        Err(error) => {
            wire.reply_error(
                &request.id,
                wire::FAILED_RPC_CODE,
                &DepotError::new("depot.internal", error, true),
            );
            return;
        }
    };
    match engine::acquire(&request.params, config, &client, wire, cancel).await {
        Ok(content) => wire.reply_result(&request.id, &content),
        Err(error) => {
            let rpc_code = if error.code == "depot.bad-params" {
                -32602
            } else {
                wire::FAILED_RPC_CODE
            };
            wire.reply_error(&request.id, rpc_code, &error);
        }
    }
}
