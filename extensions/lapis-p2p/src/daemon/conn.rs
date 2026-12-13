//! Connecting to the control socket (Unix) or named pipe (Windows).
//!
//! The daemon's go-winio listener has one connectable pipe instance per pending `Accept`,
//! so an open right after another connection can fail with `ERROR_PIPE_BUSY`; the Windows
//! connector therefore retries that error with a bounded backoff.

use std::io::{self, BufRead, Write};
use std::time::Duration;

#[cfg_attr(not(windows), allow(dead_code))]
const ERROR_PIPE_BUSY: i32 = 231;
#[cfg_attr(not(windows), allow(dead_code))]
const FIRST_SLEEP: Duration = Duration::from_millis(10);
#[cfg_attr(not(windows), allow(dead_code))]
const MAX_SLEEP: Duration = Duration::from_millis(100);
#[cfg_attr(not(windows), allow(dead_code))]
const BUDGET: Duration = Duration::from_secs(5);

#[cfg_attr(not(windows), allow(dead_code))]
fn is_pipe_busy(e: &io::Error) -> bool {
    e.raw_os_error() == Some(ERROR_PIPE_BUSY)
}

/// Calls `open`, retrying busy errors with doubling backoff (10 ms, capped at 100 ms) until
/// the summed sleeps would exceed 5 s; then the last busy error is returned unchanged.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn open_retrying<T>(
    mut open: impl FnMut() -> io::Result<T>,
    is_busy: impl Fn(&io::Error) -> bool,
    mut sleep: impl FnMut(Duration),
) -> io::Result<T> {
    let mut next = FIRST_SLEEP;
    let mut slept = Duration::ZERO;
    loop {
        match open() {
            Err(e) if is_busy(&e) => {
                if slept + next > BUDGET {
                    return Err(e);
                }
                sleep(next);
                slept += next;
                next = (next * 2).min(MAX_SLEEP);
            }
            other => return other,
        }
    }
}

/// One control connection.
pub struct Conn {
    pub reader: Box<dyn BufRead + Send>,
    pub writer: Box<dyn Write + Send>,
}

/// Opens control connections; tests substitute their own.
pub trait Connector: Send + Sync {
    fn connect(&self, address: &str) -> io::Result<Conn>;
}

/// The real socket or pipe.
pub struct SystemConnector;

#[cfg(unix)]
impl Connector for SystemConnector {
    fn connect(&self, address: &str) -> io::Result<Conn> {
        let stream = std::os::unix::net::UnixStream::connect(address)?;
        let writer = stream.try_clone()?;
        Ok(Conn {
            reader: Box::new(io::BufReader::new(stream)),
            writer: Box::new(writer),
        })
    }
}

#[cfg(windows)]
impl Connector for SystemConnector {
    fn connect(&self, address: &str) -> io::Result<Conn> {
        let file = open_retrying(
            || {
                std::fs::OpenOptions::new()
                    .read(true)
                    .write(true)
                    .open(address)
            },
            is_pipe_busy,
            std::thread::sleep,
        )?;
        let writer = file.try_clone()?;
        Ok(Conn {
            reader: Box::new(io::BufReader::new(file)),
            writer: Box::new(writer),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn busy() -> io::Error {
        io::Error::from_raw_os_error(231)
    }

    #[test]
    fn succeeds_after_busy_retries() {
        let (mut calls, mut sleeps) = (0, Vec::new());
        let r = open_retrying(
            || {
                calls += 1;
                if calls <= 3 {
                    Err(busy())
                } else {
                    Ok(calls)
                }
            },
            is_pipe_busy,
            |d| sleeps.push(d.as_millis()),
        );
        assert_eq!(r.unwrap(), 4);
        assert_eq!(sleeps, [10, 20, 40]);
    }

    #[test]
    fn budget_exhaustion_returns_busy_error() {
        let (mut calls, mut total) = (0, Duration::ZERO);
        let r: io::Result<()> = open_retrying(
            || {
                calls += 1;
                Err(busy())
            },
            is_pipe_busy,
            |d| total += d,
        );
        assert_eq!(r.unwrap_err().raw_os_error(), Some(231));
        assert!(
            total <= BUDGET && total > Duration::from_secs(4),
            "{total:?}"
        );
        assert!(calls < 100, "{calls}");
    }

    #[test]
    fn non_busy_error_returns_immediately() {
        let (mut calls, mut sleeps) = (0, 0);
        let r: io::Result<()> = open_retrying(
            || {
                calls += 1;
                Err(io::ErrorKind::NotFound.into())
            },
            is_pipe_busy,
            |_| sleeps += 1,
        );
        assert_eq!(r.unwrap_err().kind(), io::ErrorKind::NotFound);
        assert_eq!((calls, sleeps), (1, 0));
    }

    #[test]
    fn detects_pipe_busy() {
        assert!(is_pipe_busy(&busy()));
        assert!(!is_pipe_busy(&io::ErrorKind::NotFound.into()));
    }
}
