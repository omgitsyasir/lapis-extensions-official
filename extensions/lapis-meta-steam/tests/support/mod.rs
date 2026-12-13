//! A transport that answers from a table, so that no test reaches the network.

// Each test binary uses its own part of this.
#![allow(dead_code)]

use std::cell::RefCell;
use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use lapis_meta_steam::http::{Clock, Options, Response, Transport, TransportError};
use lapis_meta_steam::serve;
use serde_json::{json, Value};

const APPDETAILS: &str = "https://store.steampowered.com/api/appdetails?appids=";
const ITEMS: &str = "https://api.steampowered.com/IStoreBrowseService/GetItems/v1/?input_json=";
const ACHIEVEMENTS: &str = "https://api.steampowered.com/IPlayerService/GetGameAchievements/v1/";
pub const SCHEMA: &str = "https://api.steampowered.com/ISteamUserStats/GetSchemaForGame/v2/";
pub const PERCENTAGES: &str =
    "https://api.steampowered.com/ISteamUserStats/GetGlobalAchievementPercentagesForApp/v2/";
const CDN: &str = "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/";

struct Route {
    prefix: String,
    /// Also required in the URL.
    needle: String,
    /// Given in turn; the last one stays.
    answers: VecDeque<Response>,
}

#[derive(Default)]
pub struct FixtureTransport {
    routes: RefCell<Vec<Route>>,
    /// Every URL asked, with whether redirects were allowed.
    pub requests: RefCell<Vec<(String, bool)>>,
}

pub fn answer(status: u16, body: impl Into<Vec<u8>>) -> Response {
    Response {
        status,
        retry_after: None,
        body: body.into(),
    }
}

pub fn ok(body: impl Into<Vec<u8>>) -> Response {
    answer(200, body)
}

/// A file below `fixtures/steam/`.
pub fn fixture(name: &str) -> Vec<u8> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/steam");
    fs::read(root.join(name)).unwrap_or_else(|e| panic!("fixture {name}: {e}"))
}

pub fn fixture_json(name: &str) -> Value {
    serde_json::from_slice(&fixture(name)).unwrap()
}

impl FixtureTransport {
    /// Sets the answers for URLs starting with `prefix` and containing `needle`, replacing
    /// what was set for the same pair.
    pub fn on(&self, prefix: &str, needle: &str, answers: Vec<Response>) {
        let mut routes = self.routes.borrow_mut();
        routes.retain(|r| r.prefix != prefix || r.needle != needle);
        routes.push(Route {
            prefix: prefix.into(),
            needle: needle.into(),
            answers: answers.into(),
        });
    }

    pub fn page(&self, app: u32, answers: Vec<Response>) {
        self.on(&format!("{APPDETAILS}{app}&"), "", answers);
    }

    /// The `GetItems` call for the game itself.
    pub fn item(&self, app: u32, answers: Vec<Response>) {
        self.on(ITEMS, &format!("%22appid%22%3A{app}%7D"), answers);
    }

    /// The `GetItems` call that asks about `first_dlc`.
    pub fn dlc(&self, first_dlc: u32, answers: Vec<Response>) {
        self.item(first_dlc, answers);
    }

    pub fn achievements(&self, app: u32, answers: Vec<Response>) {
        self.on(ACHIEVEMENTS, &format!("?appid={app}&"), answers);
    }

    pub fn logo(&self, app: u32, status: u16) {
        let url = format!("{CDN}{app}/logo.png");
        self.on(&url, "", vec![answer(status, "")]);
    }

    pub fn urls(&self) -> Vec<String> {
        self.requests.borrow().iter().map(|r| r.0.clone()).collect()
    }

    fn respond(&self, url: &str, options: Options) -> Response {
        let entry = (url.to_owned(), options.follow_redirects);
        self.requests.borrow_mut().push(entry);
        let mut routes = self.routes.borrow_mut();
        let route = routes
            .iter_mut()
            .find(|r| url.starts_with(&r.prefix) && url.contains(&r.needle))
            .unwrap_or_else(|| panic!("a URL that is not in the table: {url}"));
        if route.answers.len() > 1 {
            route.answers.pop_front().unwrap()
        } else {
            route.answers[0].clone()
        }
    }
}

impl Transport for FixtureTransport {
    fn get(&self, url: &str, options: Options) -> Result<Response, TransportError> {
        Ok(self.respond(url, options))
    }

    fn head(&self, url: &str, options: Options) -> Result<u16, TransportError> {
        Ok(self.respond(url, options).status)
    }
}

/// Everything about Terraria, app 105600.
pub fn terraria() -> FixtureTransport {
    let transport = FixtureTransport::default();
    transport.page(105600, vec![ok(fixture("105600/appdetails.json"))]);
    transport.item(105600, vec![ok(fixture("105600/getitems.json"))]);
    transport.dlc(409210, vec![ok(fixture("105600/getitems_dlc.json"))]);
    transport.achievements(105600, vec![ok(fixture("105600/achievements.json"))]);
    transport.logo(105600, 200);
    transport
}

/// Celeste, app 504230, without a logo.
pub fn celeste() -> FixtureTransport {
    let transport = FixtureTransport::default();
    transport.page(504230, vec![ok(fixture("504230/appdetails.json"))]);
    transport.item(504230, vec![ok(fixture("504230/getitems.json"))]);
    transport.dlc(1092840, vec![ok(fixture("504230/getitems_dlc.json"))]);
    transport.achievements(504230, vec![ok(fixture("504230/achievements.json"))]);
    transport.logo(504230, 404);
    transport
}

/// Time that stands still.
pub struct NoSleep(Instant);

impl Default for NoSleep {
    fn default() -> Self {
        Self(Instant::now())
    }
}

impl Clock for NoSleep {
    fn now(&self) -> Instant {
        self.0
    }

    fn sleep(&self, _: Duration) {}
}

/// A data folder of its own, removed when dropped.
pub struct DataDir(pub PathBuf);

impl DataDir {
    pub fn new(name: &str) -> Self {
        let folder = format!("lapis-meta-steam-{}-{name}", std::process::id());
        let path = std::env::temp_dir().join(folder);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    pub fn with_key(name: &str, key: &str) -> Self {
        let dir = Self::new(name);
        let config = json!({ "webApiKey": key }).to_string();
        fs::write(dir.0.join("config.json"), config).unwrap();
        dir
    }
}

impl Drop for DataDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The params of a `describe` as the host sends them.
pub fn params(canonical_id: &str, language: &str, data_dir: &Path) -> Value {
    json!({
        "protocolVersion": 1,
        "capability": "metadata:steam",
        "canonicalId": canonical_id,
        "title": "A game",
        "language": language,
        "stagingDir": data_dir.join("staging"),
        "dataDir": data_dir,
    })
}

pub fn request(params: Value) -> String {
    let request = json!({"jsonrpc": "2.0", "id": 1, "method": "describe", "params": params});
    format!("{request}\n")
}

/// Runs [`serve`] and returns its output, checked to be one line.
pub fn output(transport: &FixtureTransport, line: &str) -> String {
    let mut written = Vec::new();
    let clock = NoSleep::default();
    serve(line.as_bytes(), &mut written, &clock, transport).unwrap();
    let text = String::from_utf8(written).unwrap();
    assert_eq!(text.matches('\n').count(), 1, "{text}");
    assert!(text.ends_with('\n'));
    text
}

/// The response to one raw request line.
pub fn exchange(transport: &FixtureTransport, line: &str) -> Value {
    let response: Value = serde_json::from_str(&output(transport, line)).unwrap();
    assert_eq!(response["jsonrpc"], "2.0");
    assert_eq!(response["id"], 1);
    response
}

/// The response to a `describe` of one Steam app, with no config file.
pub fn describe(transport: &FixtureTransport, app: u32, language: &str) -> Value {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("no-such-data-dir");
    let line = request(params(&format!("steam:{app}"), language, &dir));
    exchange(transport, &line)
}

/// The `result` of a response that must be a success.
pub fn result(mut response: Value) -> Value {
    assert!(response.get("error").is_none(), "{response}");
    response["result"].take()
}
