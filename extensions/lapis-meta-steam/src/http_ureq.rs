//! The real transport.

use std::time::Duration;

use ureq::http::header::RETRY_AFTER;
use ureq::{Agent, Error};

use crate::http::{Options, Response, Transport, TransportError};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_REDIRECTS: u32 = 3;
/// As many as download images at once.
const IDLE_PER_HOST: usize = 4;
const USER_AGENT: &str = concat!("lapis-meta-steam/", env!("CARGO_PKG_VERSION"));

pub struct UreqTransport {
    agent: Agent,
}

impl UreqTransport {
    /// HTTPS only.
    pub fn new() -> Self {
        Self::build(true)
    }

    /// Also speaks plain HTTP and uses no proxy, for tests against a local server.
    #[doc(hidden)]
    pub fn plain_http_for_tests() -> Self {
        Self::build(false)
    }

    fn build(https_only: bool) -> Self {
        let mut config = Agent::config_builder()
            .https_only(https_only)
            .timeout_connect(Some(CONNECT_TIMEOUT))
            .http_status_as_error(false)
            .max_redirects(MAX_REDIRECTS)
            .max_idle_connections_per_host(IDLE_PER_HOST)
            .user_agent(USER_AGENT);
        if !https_only {
            config = config.proxy(None);
        }
        Self {
            agent: config.build().into(),
        }
    }
}

impl Default for UreqTransport {
    fn default() -> Self {
        Self::new()
    }
}

impl Transport for UreqTransport {
    fn get(&self, url: &str, options: Options) -> Result<Response, TransportError> {
        let request = self.agent.get(url).config();
        let mut request = request.timeout_global(Some(options.timeout));
        if !options.follow_redirects {
            request = request.max_redirects(0).max_redirects_will_error(false);
        }
        let mut response = request.build().call().map_err(describe)?;
        let status = response.status().as_u16();
        let retry_after = response
            .headers()
            .get(RETRY_AFTER)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.trim().parse().ok())
            .map(Duration::from_secs);
        let body = response.body_mut().with_config().limit(options.max_body);
        let body = body.read_to_vec().map_err(describe)?;
        Ok(Response {
            status,
            retry_after,
            body,
        })
    }

    fn head(&self, url: &str, options: Options) -> Result<u16, TransportError> {
        let request = self.agent.head(url).config();
        let request = request.timeout_global(Some(options.timeout)).build();
        let response = request.call().map_err(describe)?;
        Ok(response.status().as_u16())
    }
}

/// Words that name neither the URL nor anything of it.
fn describe(error: Error) -> TransportError {
    let (reason, transient) = match error {
        Error::Timeout(_) => ("the request timed out".to_owned(), true),
        Error::HostNotFound => ("the host was not found".to_owned(), true),
        Error::ConnectionFailed => ("the connection failed".to_owned(), true),
        Error::Io(error) => (format!("network error: {}", error.kind()), true),
        Error::BodyExceedsLimit(_) => ("the answer is too large".to_owned(), false),
        Error::TooManyRedirects => ("too many redirects".to_owned(), false),
        Error::RequireHttpsOnly(_) => ("a redirect left HTTPS".to_owned(), false),
        _ => ("the request failed".to_owned(), true),
    };
    TransportError { reason, transient }
}
