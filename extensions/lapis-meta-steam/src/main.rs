//! Wiring only. stdout carries the response and nothing else.

#![deny(clippy::print_stdout, clippy::unwrap_used, clippy::expect_used)]

use std::io::{self, BufRead, BufReader, Read};
use std::process::{self, ExitCode};
use std::thread;

use lapis_meta_steam::http::SystemClock;
use lapis_meta_steam::http_ureq::UreqTransport;
use lapis_meta_steam::serve;

/// The longest request or `cancel` line read.
const MAX_LINE: u64 = 1024 * 1024;

fn main() -> ExitCode {
    let mut stdin = BufReader::new(io::stdin());
    let mut request = Vec::new();
    if let Err(error) = (&mut stdin).take(MAX_LINE).read_until(b'\n', &mut request) {
        eprintln!("could not read the request: {error}");
        return ExitCode::FAILURE;
    }
    // Ends the process when the host cancels.
    thread::spawn(move || {
        if cancelled(stdin) {
            process::exit(0);
        }
    });

    let transport = UreqTransport::new();
    let mut stdout = io::stdout().lock();
    match serve(request.as_slice(), &mut stdout, &SystemClock, &transport) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("could not write the response: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Reads until a `cancel` arrives. The end of stdin is not one.
fn cancelled(mut stdin: impl BufRead) -> bool {
    let mut line = Vec::new();
    loop {
        line.clear();
        match (&mut stdin).take(MAX_LINE).read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => return false,
            Ok(_) => {
                let message = serde_json::from_slice::<serde_json::Value>(&line);
                if message.is_ok_and(|m| m["method"] == "cancel") {
                    return true;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::cancelled;

    #[test]
    fn only_a_cancel_line_cancels() {
        let cancel = "{\"jsonrpc\":\"2.0\",\"method\":\"cancel\"}\n";
        let after_noise = format!("noise\n\n{cancel}");
        assert!(cancelled(cancel.as_bytes()));
        assert!(cancelled(after_noise.as_bytes()));
        assert!(!cancelled("".as_bytes()));
        assert!(!cancelled("{\"method\":\"describe\"}\n".as_bytes()));
    }
}
