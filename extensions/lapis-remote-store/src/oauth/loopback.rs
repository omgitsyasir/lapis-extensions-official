//! The loopback redirect listener (RFC 8252): binds 127.0.0.1, waits for
//! `GET /callback?code=..&state=..`, answers with a tiny static page.

use std::time::Duration;

use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};

use super::Provider;
use crate::{Result, StoreError};

const MAX_HEAD: usize = 8 * 1024;
/// A connection that sends no complete request head in this time is dropped.
const READ_TIMEOUT: Duration = Duration::from_secs(5);
const OK_PAGE: &str =
    "<!doctype html><title>Lapis</title><p>Lapis is authorized. You can close this tab.</p>";
const FAIL_PAGE: &str =
    "<!doctype html><title>Lapis</title><p>Authorization failed. Return to Lapis.</p>";

/// A bound listener and the redirect URI that points at it.
#[derive(Debug)]
pub struct Loopback {
    listener: TcpListener,
    redirect_uri: String,
}

/// What one request to the listener means.
#[derive(Debug, PartialEq, Eq)]
pub enum CallbackOutcome {
    /// Another path (such as `/favicon.ico`): answer 404 and keep waiting.
    NotCallback,
    Code(String),
    Failed(StoreError),
}

/// Binds `127.0.0.1:<port>`; `None` uses the provider default or an ephemeral port.
pub async fn bind(provider: Provider, port: Option<u16>) -> Result<Loopback> {
    let port = port.or(provider.default_port()).unwrap_or(0);
    let listener = TcpListener::bind(("127.0.0.1", port))
        .await
        .map_err(|e| StoreError::oauth(format!("cannot listen on 127.0.0.1 port {port}: {e}")))?;
    let local = listener
        .local_addr()
        .map_err(|e| StoreError::oauth(format!("loopback address: {e}")))?;
    let redirect_uri = redirect_uri_for(provider, local.port());
    Ok(Loopback {
        listener,
        redirect_uri,
    })
}

/// The redirect URI sent to the provider; it must match the app registration:
/// Google `http://127.0.0.1:<port>/callback` (desktop clients accept any loopback port),
/// Microsoft `http://localhost:<port>/callback` (register `http://localhost/callback`; the
/// port is ignored for localhost, the path is not), Dropbox
/// `http://127.0.0.1:53682/callback` (registered exactly).
pub fn redirect_uri_for(provider: Provider, port: u16) -> String {
    format!("http://{}:{port}/callback", provider.redirect_host())
}

/// The target of a `GET <target> HTTP/1.x` request line.
pub fn parse_request_target(head: &str) -> Option<&str> {
    let line = head.lines().next()?;
    let mut parts = line.split(' ');
    let (method, target, version) = (parts.next()?, parts.next()?, parts.next()?);
    let ok = method == "GET"
        && target.starts_with('/')
        && version.starts_with("HTTP/1.")
        && parts.next().is_none();
    ok.then_some(target)
}

/// Interprets a request target against the expected `state`.
pub fn parse_callback(target: &str, expected_state: &str) -> CallbackOutcome {
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    if path != "/callback" {
        return CallbackOutcome::NotCallback;
    }
    let mut code = None;
    let mut state = None;
    let mut error = None;
    let mut description = None;
    for (k, v) in url::form_urlencoded::parse(query.as_bytes()) {
        match k.as_ref() {
            "code" => code = Some(v.into_owned()),
            "state" => state = Some(v.into_owned()),
            "error" => error = Some(v.into_owned()),
            "error_description" => description = Some(v.into_owned()),
            _ => {}
        }
    }
    if let Some(error) = error {
        let message = match description {
            Some(d) => format!("{error}: {d}"),
            None => error,
        };
        return CallbackOutcome::Failed(StoreError::oauth(message));
    }
    if state.as_deref() != Some(expected_state) {
        return CallbackOutcome::Failed(StoreError::oauth("state mismatch"));
    }
    match code {
        Some(c) if !c.is_empty() => CallbackOutcome::Code(c),
        _ => CallbackOutcome::Failed(StoreError::oauth("no code")),
    }
}

async fn read_head(stream: &mut TcpStream) -> Option<String> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 1024];
    while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
        if buf.len() > MAX_HEAD {
            return None;
        }
        let n = stream.read(&mut chunk).await.ok()?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    String::from_utf8(buf).ok()
}

async fn respond(stream: &mut TcpStream, status: &str, body: &str) {
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes()).await;
    let _ = stream.shutdown().await;
}

impl Loopback {
    pub fn redirect_uri(&self) -> &str {
        &self.redirect_uri
    }

    /// Waits for the browser redirect; the code is never logged.
    pub async fn wait_for_code(self, expected_state: &str, timeout: Duration) -> Result<String> {
        let wait = async {
            loop {
                let Ok((mut stream, _)) = self.listener.accept().await else {
                    continue;
                };
                let head = tokio::time::timeout(READ_TIMEOUT, read_head(&mut stream)).await;
                let Ok(Some(head)) = head else {
                    respond(&mut stream, "400 Bad Request", "").await;
                    continue;
                };
                let Some(target) = parse_request_target(&head) else {
                    respond(&mut stream, "400 Bad Request", "").await;
                    continue;
                };
                match parse_callback(target, expected_state) {
                    CallbackOutcome::NotCallback => {
                        respond(&mut stream, "404 Not Found", "").await;
                    }
                    CallbackOutcome::Code(code) => {
                        respond(&mut stream, "200 OK", OK_PAGE).await;
                        return Ok(code);
                    }
                    CallbackOutcome::Failed(err) => {
                        respond(&mut stream, "200 OK", FAIL_PAGE).await;
                        return Err(err);
                    }
                }
            }
        };
        tokio::time::timeout(timeout, wait)
            .await
            .unwrap_or_else(|_| Err(StoreError::oauth("timed out waiting for the browser")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_redirect_uris() {
        assert_eq!(
            redirect_uri_for(Provider::Google, 50123),
            "http://127.0.0.1:50123/callback"
        );
        assert_eq!(
            redirect_uri_for(Provider::Microsoft, 50123),
            "http://localhost:50123/callback"
        );
        let dropbox = Provider::Dropbox.default_port().unwrap();
        assert_eq!(
            redirect_uri_for(Provider::Dropbox, dropbox),
            "http://127.0.0.1:53682/callback"
        );
    }
}
