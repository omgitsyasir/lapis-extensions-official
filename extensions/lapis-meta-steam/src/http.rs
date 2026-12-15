//! Requests with retries and an overall deadline, over a replaceable transport and clock.

use std::thread;
use std::time::{Duration, Instant, SystemTime};

use serde::de::DeserializeOwned;

use crate::error::Error;

/// The longest one request may take.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);
/// The longest all requests of one `describe` may take.
const DEADLINE: Duration = Duration::from_secs(90);
/// The waits before the retries; their number is the number of retries.
const BACKOFF: [Duration; 2] = [Duration::from_secs(1), Duration::from_secs(3)];
/// The longest the one attempt of a keyed request may take, so that a failing key leaves
/// time for the keyless requests.
const KEYED_TIMEOUT: Duration = Duration::from_secs(10);
/// The longest the one attempt of an optional source may take.
const ONCE_TIMEOUT: Duration = Duration::from_secs(10);
/// The largest body of an API answer.
pub const MAX_API_BODY: u64 = 4 * 1024 * 1024;
/// A `Retry-After` longer than this is not waited for.
const MAX_RETRY_AFTER: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Default)]
pub struct Response {
    pub status: u16,
    pub retry_after: Option<Duration>,
    pub body: Vec<u8>,
}

/// Why there is no response. Holds no URL.
#[derive(Debug, Clone)]
pub struct TransportError {
    pub reason: String,
    /// False when the same request would fail the same way.
    pub transient: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct Options {
    pub timeout: Duration,
    /// Off for requests that carry a key.
    pub follow_redirects: bool,
    /// A larger body is a failure.
    pub max_body: u64,
}

/// Every status is a response; only the lack of one is an error.
pub trait Transport {
    fn get(&self, url: &str, options: Options) -> Result<Response, TransportError>;
    fn head(&self, url: &str, options: Options) -> Result<u16, TransportError>;
}

pub trait Clock {
    fn now(&self) -> Instant;
    fn sleep(&self, time: Duration);
    /// The date and time, for what is kept between runs.
    fn wall(&self) -> SystemTime;
}

pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Instant {
        Instant::now()
    }

    fn sleep(&self, time: Duration) {
        thread::sleep(time);
    }

    fn wall(&self) -> SystemTime {
        SystemTime::now()
    }
}

/// The requests of one `describe`.
pub struct Client<'a> {
    transport: &'a dyn Transport,
    clock: &'a dyn Clock,
    deadline: Instant,
}

impl<'a> Client<'a> {
    pub fn new(transport: &'a dyn Transport, clock: &'a dyn Clock) -> Self {
        let deadline = clock.now() + DEADLINE;
        Self {
            transport,
            clock,
            deadline,
        }
    }

    /// GET with retries. A status that retrying cannot change is returned as it is.
    pub fn get(&self, url: &str) -> Result<Response, Error> {
        self.send(url)
    }

    /// GET for a URL that holds a key: one attempt, and redirects are not followed.
    pub fn get_keyed(&self, url: &str) -> Result<Response, Error> {
        self.once(url, false, KEYED_TIMEOUT)
    }

    /// GET for an optional source: one attempt, briefly, and redirects are followed.
    pub fn get_once(&self, url: &str) -> Result<Response, Error> {
        self.once(url, true, ONCE_TIMEOUT)
    }

    fn once(&self, url: &str, follow_redirects: bool, cap: Duration) -> Result<Response, Error> {
        let mut options = self.options(follow_redirects)?;
        options.timeout = options.timeout.min(cap);
        match self.transport.get(url, options) {
            Ok(response) if response.status == 429 => Err(Error::RateLimited),
            Ok(response) if response.status >= 500 => Err(Error::Unavailable),
            Ok(response) => Ok(response),
            Err(error) => Err(failed(&error)),
        }
    }

    /// The JSON body of a successful GET.
    pub fn get_json<T: DeserializeOwned>(&self, url: &str) -> Result<T, Error> {
        json(&self.get(url)?)
    }

    /// The status of one HEAD, not retried.
    pub fn head(&self, url: &str) -> Result<u16, Error> {
        let options = self.options(true)?;
        self.transport
            .head(url, options)
            .map_err(|_| Error::Unavailable)
    }

    fn options(&self, follow_redirects: bool) -> Result<Options, Error> {
        let left = self.deadline.saturating_duration_since(self.clock.now());
        if left.is_zero() {
            return Err(Error::Unavailable);
        }
        Ok(Options {
            timeout: left.min(REQUEST_TIMEOUT),
            follow_redirects,
            max_body: MAX_API_BODY,
        })
    }

    fn send(&self, url: &str) -> Result<Response, Error> {
        let mut retries = BACKOFF.into_iter();
        loop {
            let options = self.options(true)?;
            let (failed, asked) = match self.transport.get(url, options) {
                Ok(response) if response.status == 429 => {
                    (Error::RateLimited, response.retry_after)
                }
                Ok(response) if response.status >= 500 => {
                    (Error::Unavailable, response.retry_after)
                }
                Ok(response) => return Ok(response),
                Err(error) => match failed(&error) {
                    Error::Unavailable => (Error::Unavailable, None),
                    lasting => return Err(lasting),
                },
            };
            if asked.is_some_and(|wait| wait > MAX_RETRY_AFTER) {
                return Err(Error::RateLimited);
            }
            let Some(backoff) = retries.next() else {
                return Err(failed);
            };
            let wait = asked.unwrap_or(backoff);
            if self.clock.now() + wait >= self.deadline {
                return Err(failed);
            }
            self.clock.sleep(wait);
        }
    }
}

/// What a request without a response comes to.
fn failed(error: &TransportError) -> Error {
    eprintln!("request failed: {}", error.reason);
    if error.transient {
        Error::Unavailable
    } else {
        Error::BadResponse("Steam's answer could not be read")
    }
}

/// Reads the body of a successful response.
pub fn json<T: DeserializeOwned>(response: &Response) -> Result<T, Error> {
    if !(200..300).contains(&response.status) {
        eprintln!("Steam answered with status {}", response.status);
        return Err(Error::BadResponse("Steam refused a request"));
    }
    serde_json::from_slice(&response.body)
        .map_err(|_| Error::BadResponse("Steam's answer was not understood"))
}

#[cfg(test)]
#[path = "http_tests.rs"]
mod tests;
