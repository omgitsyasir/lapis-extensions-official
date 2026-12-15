use std::cell::{Cell, RefCell};
use std::collections::VecDeque;

use super::*;

/// Answers in the order given; time passes only when slept or per request.
struct Script {
    answers: RefCell<VecDeque<Result<Response, TransportError>>>,
    waits: RefCell<Vec<u64>>,
    timeouts: RefCell<Vec<u64>>,
    redirects: RefCell<Vec<bool>>,
    start: Instant,
    elapsed: Cell<Duration>,
    request_takes: Duration,
}

impl Script {
    fn new(answers: Vec<Result<Response, TransportError>>) -> Self {
        Self {
            answers: RefCell::new(answers.into()),
            waits: RefCell::default(),
            timeouts: RefCell::default(),
            redirects: RefCell::default(),
            start: Instant::now(),
            elapsed: Cell::default(),
            request_takes: Duration::ZERO,
        }
    }
}

impl Transport for Script {
    fn get(&self, _: &str, options: Options) -> Result<Response, TransportError> {
        self.timeouts.borrow_mut().push(options.timeout.as_secs());
        self.redirects.borrow_mut().push(options.follow_redirects);
        self.elapsed.set(self.elapsed.get() + self.request_takes);
        let next = self.answers.borrow_mut().pop_front();
        next.expect("one more request")
    }

    fn head(&self, _: &str, _: Options) -> Result<u16, TransportError> {
        Ok(200)
    }
}

impl Clock for Script {
    fn now(&self) -> Instant {
        self.start + self.elapsed.get()
    }

    fn wall(&self) -> SystemTime {
        SystemTime::UNIX_EPOCH
    }

    fn sleep(&self, time: Duration) {
        self.waits.borrow_mut().push(time.as_secs());
        self.elapsed.set(self.elapsed.get() + time);
    }
}

fn status(status: u16, retry_after: Option<u64>) -> Result<Response, TransportError> {
    Ok(Response {
        status,
        retry_after: retry_after.map(Duration::from_secs),
        body: Vec::new(),
    })
}

fn broken(transient: bool) -> Result<Response, TransportError> {
    Err(TransportError {
        reason: "broken".into(),
        transient,
    })
}

fn get(script: &Script) -> Result<u16, Error> {
    Client::new(script, script).get("u").map(|r| r.status)
}

#[test]
fn server_errors_are_retried_with_backoff() {
    let script = Script::new(vec![status(500, None), broken(true), status(200, None)]);
    assert_eq!(get(&script), Ok(200));
    assert_eq!(*script.waits.borrow(), [1, 3]);
}

#[test]
fn gives_up_after_two_retries() {
    let script = Script::new(vec![broken(true), broken(true), status(503, None)]);
    assert_eq!(get(&script), Err(Error::Unavailable));
    let script = Script::new(vec![
        status(429, None),
        status(429, None),
        status(429, None),
    ]);
    assert_eq!(get(&script), Err(Error::RateLimited));
}

#[test]
fn a_short_retry_after_is_honoured_and_a_long_one_fails_at_once() {
    let script = Script::new(vec![status(429, Some(10)), status(200, None)]);
    assert_eq!(get(&script), Ok(200));
    assert_eq!(*script.waits.borrow(), [10]);

    let script = Script::new(vec![status(429, Some(11))]);
    assert_eq!(get(&script), Err(Error::RateLimited));
    assert!(script.waits.borrow().is_empty());
}

#[test]
fn other_statuses_and_lasting_failures_are_not_retried() {
    let script = Script::new(vec![status(404, None)]);
    assert_eq!(get(&script), Ok(404));
    let script = Script::new(vec![broken(false)]);
    assert!(matches!(get(&script), Err(Error::BadResponse(_))));
}

#[test]
fn a_keyed_request_is_tried_once_and_briefly() {
    let cases = [
        (status(429, Some(1)), Error::RateLimited),
        (status(500, None), Error::Unavailable),
        (broken(true), Error::Unavailable),
    ];
    for (answer, expected) in cases {
        let script = Script::new(vec![answer]);
        let got = Client::new(&script, &script).get_keyed("u");
        assert_eq!(got.map(|r| r.status), Err(expected));
        assert!(script.waits.borrow().is_empty());
        assert_eq!(*script.timeouts.borrow(), [10]);
    }
    let script = Script::new(vec![broken(false)]);
    let got = Client::new(&script, &script).get_keyed("u");
    assert!(matches!(got, Err(Error::BadResponse(_))));
    let script = Script::new(vec![status(403, None)]);
    let got = Client::new(&script, &script).get_keyed("u");
    assert_eq!(got.map(|r| r.status), Ok(403));
}

#[test]
fn the_deadline_bounds_every_request() {
    let answers = (0..5).map(|_| status(200, None)).collect();
    let mut script = Script::new(answers);
    script.request_takes = Duration::from_secs(20);
    let client = Client::new(&script, &script);
    for _ in 0..5 {
        client.get("u").unwrap();
    }
    assert_eq!(client.get("u").map(|r| r.status), Err(Error::Unavailable));
    assert_eq!(*script.timeouts.borrow(), [20, 20, 20, 20, 10]);
}

#[test]
fn an_optional_request_is_tried_once_briefly_and_follows_redirects() {
    let cases = [
        (status(500, None), Err(Error::Unavailable)),
        (status(429, None), Err(Error::RateLimited)),
        (status(404, None), Ok(404)),
        (status(200, None), Ok(200)),
    ];
    for (answer, expected) in cases {
        // A second answer would be taken by a retry.
        let script = Script::new(vec![answer, status(200, None)]);
        let got = Client::new(&script, &script).get_once("u");
        assert_eq!(got.map(|r| r.status), expected);
        assert_eq!(script.answers.borrow().len(), 1);
        assert!(script.waits.borrow().is_empty());
        assert_eq!(*script.timeouts.borrow(), [10]);
        assert_eq!(*script.redirects.borrow(), [true]);
    }
    let script = Script::new(vec![status(403, None)]);
    Client::new(&script, &script).get_keyed("u").unwrap();
    assert_eq!(*script.redirects.borrow(), [false]);
}
