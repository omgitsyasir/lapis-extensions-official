//! In-process wire harness: `serve` over in-memory pipes with memory secrets, a fake token
//! endpoint and captured logs. Offline: nothing leaves the process except 127.0.0.1 sockets.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lapis_remote_store::oauth::token::{HttpPost, HttpResponse};
use lapis_remote_store::{serve, Deps, MemorySecretStore, SecretStore, StoreError};
use serde_json::{json, Value};
use tokio::io::{
    AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader, DuplexStream,
};
use tokio::task::JoinHandle;

use super::FAST;

pub const RID: &str = "3c1d0000-0000-4000-8000-000000000001";
pub const DEVICE: &str = "9e2a0000-0000-4000-8000-000000000001";
const WAIT: Duration = Duration::from_secs(10);

/// A token endpoint that answers a canned token set and records every form it got.
#[derive(Default)]
pub struct FakeHttp {
    pub forms: Mutex<Vec<Vec<(String, String)>>>,
}

impl HttpPost for FakeHttp {
    async fn post_form(
        &self,
        _url: &str,
        form: &[(String, String)],
    ) -> lapis_remote_store::Result<HttpResponse> {
        self.forms.lock().unwrap().push(form.to_vec());
        Ok(HttpResponse {
            status: 200,
            body: br#"{"refresh_token":"fake-refresh-token","access_token":"fake-access"}"#
                .to_vec(),
        })
    }
}

/// Every call fails as if the OS keychain were unreachable.
pub struct FailingSecretStore;

impl SecretStore for FailingSecretStore {
    fn get(&self, _: &str, _: &str) -> lapis_remote_store::Result<Option<String>> {
        Err(StoreError::secret_store_unavailable("no keychain"))
    }
    fn set(&self, _: &str, _: &str, _: &str) -> lapis_remote_store::Result<()> {
        Err(StoreError::secret_store_unavailable("no keychain"))
    }
    fn delete(&self, _: &str, _: &str) -> lapis_remote_store::Result<()> {
        Err(StoreError::secret_store_unavailable("no keychain"))
    }
}

pub struct Wire {
    input: Option<DuplexStream>,
    output: BufReader<DuplexStream>,
    /// Messages read while waiting for something else.
    pub buffered: VecDeque<Value>,
    /// Raw text of every line received.
    pub lines: Vec<String>,
    pub task: Option<JoinHandle<std::io::Result<()>>>,
    pub logs: Arc<Mutex<Vec<String>>>,
    pub secrets: Arc<MemorySecretStore>,
    pub http: Arc<FakeHttp>,
    pub dir: tempfile::TempDir,
    next_id: u64,
}

impl Wire {
    pub fn start() -> Self {
        let secrets = Arc::new(MemorySecretStore::default());
        Self::start_with(secrets.clone(), secrets)
    }

    /// `own` is the sidecar's store; `memory` is what tests inspect.
    pub fn start_with(own: Arc<dyn SecretStore>, memory: Arc<MemorySecretStore>) -> Self {
        let (input, server_in) = tokio::io::duplex(1 << 20);
        let (server_out, output) = tokio::io::duplex(1 << 20);
        let logs = Arc::new(Mutex::new(Vec::new()));
        let http = Arc::new(FakeHttp::default());
        let sink = logs.clone();
        let deps = Deps {
            secrets: own,
            http: http.clone(),
            kdf: FAST,
            authorize_timeout: Duration::from_secs(5),
            log: Arc::new(move |line: &str| sink.lock().unwrap().push(line.to_owned())),
        };
        let task = tokio::spawn(serve(server_in, server_out, deps));
        Self {
            input: Some(input),
            output: BufReader::new(output),
            buffered: VecDeque::new(),
            lines: Vec::new(),
            task: Some(task),
            logs,
            secrets: memory,
            http,
            dir: tempfile::tempdir().unwrap(),
            next_id: 1000,
        }
    }

    pub async fn send_text(&mut self, text: &str) {
        let input = self.input.as_mut().expect("input open");
        input.write_all(text.as_bytes()).await.unwrap();
        input.write_all(b"\n").await.unwrap();
    }

    pub async fn send(&mut self, msg: &Value) {
        self.send_text(&msg.to_string()).await;
    }

    /// Closes stdin.
    pub fn close_input(&mut self) {
        self.input = None;
    }

    /// The next message from the sidecar (`None` at the end of its output).
    pub async fn read(&mut self) -> Option<Value> {
        let mut line = String::new();
        let n = tokio::time::timeout(WAIT, self.output.read_line(&mut line))
            .await
            .expect("timed out waiting for the sidecar")
            .unwrap();
        if n == 0 {
            return None;
        }
        self.lines.push(line.trim_end().to_owned());
        Some(serde_json::from_str(&line).expect("one JSON object per line"))
    }

    /// The response to `id`, buffering everything else.
    pub async fn response(&mut self, id: &Value) -> Value {
        if let Some(i) = self.buffered.iter().position(|m| is_response_to(m, id)) {
            return self.buffered.remove(i).unwrap();
        }
        loop {
            let msg = self.read().await.expect("output ended before the response");
            if is_response_to(&msg, id) {
                return msg;
            }
            self.buffered.push_back(msg);
        }
    }

    /// The next notification named `method`, buffering everything else.
    pub async fn notification(&mut self, method: &str) -> Value {
        if let Some(i) = self.buffered.iter().position(|m| m["method"] == method) {
            return self.buffered.remove(i).unwrap();
        }
        loop {
            let msg = self
                .read()
                .await
                .expect("output ended before the notification");
            if msg["method"] == method {
                return msg;
            }
            self.buffered.push_back(msg);
        }
    }

    /// Sends a request with a fresh id and returns its whole response.
    pub async fn call(&mut self, method: &str, params: Value) -> Value {
        self.next_id += 1;
        let id = json!(self.next_id);
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))
            .await;
        self.response(&id).await
    }

    /// `result` of a call that must succeed.
    pub async fn ok(&mut self, method: &str, params: Value) -> Value {
        let r = self.call(method, params).await;
        assert!(r.get("error").is_none(), "{method} failed: {r}");
        r["result"].clone()
    }

    /// `error.data.code` of a call that must fail.
    pub async fn err_code(&mut self, method: &str, params: Value) -> String {
        let r = self.call(method, params).await;
        r["error"]["data"]["code"]
            .as_str()
            .unwrap_or_else(|| panic!("{method} did not fail with a code: {r}"))
            .to_owned()
    }

    pub async fn notify(&mut self, method: &str, params: Value) {
        self.send(&json!({"jsonrpc": "2.0", "method": method, "params": params}))
            .await;
    }

    pub async fn init(&mut self, host_params: Value) {
        let r = self
            .ok(
                "initialize",
                json!({"protocolVersion": 1, "kind": "Remote", "deviceId": DEVICE,
                    "engineVersion": "0.1.0-beta.9", "remoteIds": [RID], "hostParams": host_params}),
            )
            .await;
        assert_eq!(r, json!({"protocolVersion": 1}));
    }

    /// A fresh folder for an `fs` remote.
    pub fn fs_root(&self, name: &str) -> String {
        let root = self.dir.path().join(name);
        std::fs::create_dir_all(&root).unwrap();
        root.to_string_lossy().into_owned()
    }

    pub async fn configure(&mut self, config: Value) {
        let r = self
            .ok(
                "configure",
                json!({"remoteId": RID, "config": config, "secrets": {}}),
            )
            .await;
        assert_eq!(r, json!({}));
    }

    /// initialize, configure an `fs` remote and read its status (which sets up an
    /// unencrypted remote). Returns the root.
    pub async fn ready_fs(&mut self, encryption: &str) -> String {
        self.init(json!({})).await;
        let root = self.fs_root("remote");
        self.configure(json!({"backend": "fs", "root": root, "encryption": encryption}))
            .await;
        if encryption == "none" {
            let st = self.ok("status", json!({"remoteId": RID})).await;
            assert_eq!(st, json!({"state": "ok"}));
        }
        root
    }

    pub fn log_text(&self) -> String {
        self.logs.lock().unwrap().join("\n")
    }

    /// Sends `shutdown` and waits for `serve` to return and the output to end.
    pub async fn shutdown(&mut self) {
        self.notify("shutdown", Value::Null).await;
        self.expect_closed().await;
    }

    pub async fn expect_closed(&mut self) {
        let task = self.task.take().expect("serve task");
        tokio::time::timeout(WAIT, task)
            .await
            .expect("serve did not return")
            .unwrap()
            .unwrap();
        while let Some(msg) = self.read().await {
            self.buffered.push_back(msg);
        }
    }
}

pub fn is_response_to(msg: &Value, id: &Value) -> bool {
    msg.get("method").is_none() && msg.get("id") == Some(id)
}

/// Plays the browser: opens the redirect URI of `auth_url` with `query` (plus the state).
pub async fn browser(auth_url: &str, query: &str) {
    let url = url::Url::parse(auth_url).unwrap();
    let get = |k: &str| {
        url.query_pairs()
            .find(|(n, _)| n == k)
            .map(|(_, v)| v.into_owned())
            .unwrap()
    };
    let redirect = url::Url::parse(&get("redirect_uri")).unwrap();
    assert_eq!(redirect.host_str(), Some("127.0.0.1"));
    let addr = format!("127.0.0.1:{}", redirect.port().unwrap());
    let mut s = tokio::net::TcpStream::connect(addr).await.unwrap();
    let state = get("state");
    let head = format!("GET /callback?{query}&state={state} HTTP/1.1\r\nHost: x\r\n\r\n");
    s.write_all(head.as_bytes()).await.unwrap();
    let mut body = String::new();
    let _ = s.read_to_string(&mut body).await;
    assert!(body.starts_with("HTTP/1.1 200"), "{body}");
}
