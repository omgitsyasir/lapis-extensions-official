//! Wiring only. stdout carries protocol lines and nothing else.

#![cfg_attr(
    not(test),
    deny(clippy::print_stdout, clippy::unwrap_used, clippy::expect_used)
)]

use std::io::{self, BufRead, BufReader, Read};
use std::process;
use std::sync::mpsc::channel;
use std::thread;

use lapis_p2p::{Input, SystemClock, SystemConnector, Timing};

/// The longest request or `cancel` line read.
const MAX_LINE: u64 = 1024 * 1024;

fn main() {
    let mut stdin = BufReader::new(io::stdin());
    let mut request = Vec::new();
    if let Err(error) = (&mut stdin).take(MAX_LINE).read_until(b'\n', &mut request) {
        eprintln!("could not read the request: {error}");
        process::exit(1);
    }
    let (sender, receiver) = channel();
    let cancel = sender.clone();
    thread::spawn(move || {
        let mut line = Vec::new();
        loop {
            line.clear();
            match (&mut stdin).take(MAX_LINE).read_until(b'\n', &mut line) {
                Ok(0) | Err(_) => return,
                Ok(_) => {
                    let is_cancel = serde_json::from_slice::<serde_json::Value>(&line)
                        .ok()
                        .is_some_and(|v| {
                            v.get("method").and_then(|m| m.as_str()) == Some("cancel")
                        });
                    if is_cancel {
                        let _ = cancel.send(Input::Cancel);
                    }
                }
            }
        }
    });
    let mut stdout = io::stdout().lock();
    let result = lapis_p2p::run(
        &request,
        (sender, receiver),
        &mut stdout,
        &SystemConnector,
        &SystemClock::new(),
        &Timing::default(),
    );
    let code = match result {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("could not write the response: {error}");
            1
        }
    };
    process::exit(code);
}
