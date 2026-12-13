//! Steam metadata and achievement schema provider: one `describe` request in, one response
//! line out. See `README.md`.

#![cfg_attr(
    not(test),
    deny(clippy::print_stdout, clippy::unwrap_used, clippy::expect_used)
)]

mod achievement_source;
pub mod config;
pub mod description;
pub mod error;
pub mod http;
pub mod http_ureq;
pub mod language;
mod map;
mod media;
mod resolve;
mod steam;
mod text;
mod wire;

use std::io::{self, BufRead, Write};

use http::{Client, Clock, Transport};

/// Longer request lines than this are not read.
const MAX_REQUEST: u64 = 1024 * 1024;

/// Reads one `describe` request from `input` and writes its one response to `output`.
/// `clock` paces retries and the deadlines. Image files go into the request's `stagingDir`.
pub fn serve(
    input: impl BufRead,
    output: &mut dyn Write,
    clock: &(dyn Clock + Sync),
    transport: &(dyn Transport + Sync),
) -> io::Result<()> {
    let mut line = Vec::new();
    input.take(MAX_REQUEST).read_until(b'\n', &mut line)?;
    let answer = wire::parse(&line).and_then(|request| {
        let key = config::load_key(&request.data_dir);
        let client = Client::new(transport, clock);
        let mut description = resolve::describe(&client, &request, key.as_ref())?;
        if let Some(staging_dir) = &request.staging_dir {
            media::stage(&mut description, staging_dir, transport, clock);
        }
        Ok(description)
    });
    output.write_all(&wire::response(answer))?;
    output.flush()
}
