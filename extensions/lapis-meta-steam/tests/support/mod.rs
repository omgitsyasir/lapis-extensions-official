//! A transport that answers from a table, so that no test reaches the network.

// Each test binary uses its own part of this.
#![allow(dead_code, unused_imports)]

mod local;
pub mod presence;
mod rules;
pub mod search;

use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use lapis_meta_steam::http::{Clock, Options, Response, Transport, TransportError, MAX_API_BODY};
use lapis_meta_steam::{serve_with, AppInfoError, AppInfoSource};
use serde_json::{json, Value};

pub use local::{DataDir, NoSleep};
pub use rules::{assert_engine_rules, copyable, list};

const APPDETAILS: &str = "https://store.steampowered.com/api/appdetails?appids=";
const ITEMS: &str = "https://api.steampowered.com/IStoreBrowseService/GetItems/v1/?input_json=";
pub const ACHIEVEMENTS: &str =
    "https://api.steampowered.com/IPlayerService/GetGameAchievements/v1/";
pub const SCHEMA: &str = "https://api.steampowered.com/ISteamUserStats/GetSchemaForGame/v2/";
pub const PERCENTAGES: &str =
    "https://api.steampowered.com/ISteamUserStats/GetGlobalAchievementPercentagesForApp/v2/";
/// The fake PICS app info source the fixtures answer; the real one is Steam's Connection
/// Manager.
pub const PICS: &str = "pics://appinfo/";
const CDN: &str = "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/";
/// The hosts the fixtures' images are on.
pub const IMAGE_HOSTS: [&str; 4] = [
    "https://shared.fastly.steamstatic.com/",
    "https://shared.akamai.steamstatic.com/",
    "https://cdn.akamai.steamstatic.com/",
    "https://steamcdn-a.akamaihd.net/",
];
/// An obviously made-up Web API key.
pub const FAKE_KEY: &str = "0123456789abcdef0123456789abcdef";
pub const JPEG: &[u8] = b"\xff\xd8\xff\xe0 a tiny picture";
pub const PNG: &[u8] = b"\x89PNG\r\n\x1a\n a tiny picture";

struct Route {
    prefix: String,
    /// Also required in the URL.
    needle: String,
    /// Given in turn; the last one stays.
    answers: VecDeque<Response>,
}

#[derive(Default)]
pub struct FixtureTransport {
    routes: Mutex<Vec<Route>>,
    /// Every URL asked, with whether redirects were allowed.
    pub requests: Mutex<Vec<(String, bool)>>,
    /// The URLs asked with GET.
    gets: Mutex<Vec<String>>,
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
    /// what was set for the same pair. The longest match answers.
    pub fn on(&self, prefix: &str, needle: &str, answers: Vec<Response>) {
        let mut routes = self.routes.lock().unwrap();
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

    /// The PICS app info of `app`, in the fixtures' trimmed JSON shape (a mirror answer).
    pub fn appinfo(&self, app: u32, answers: Vec<Response>) {
        self.on(&format!("{PICS}{app}"), "", answers);
    }

    pub fn logo(&self, app: u32, status: u16) {
        self.on(&logo_url(app), "", vec![answer(status, "")]);
    }

    /// The keyed schema and the percentages of a game that has fixtures for them.
    pub fn keyed(&self, app: u32) {
        let schema = ok(fixture(&format!("{app}/schema.json")));
        self.on(SCHEMA, "", vec![schema]);
        let percentages = ok(fixture(&format!("{app}/percentages.json")));
        self.on(PERCENTAGES, "", vec![percentages]);
    }

    /// Every image is a JPEG, but the logo, where there is one, is a PNG.
    pub fn images(&self, logo_of: Option<u32>) {
        for host in IMAGE_HOSTS {
            self.on(host, "", vec![ok(JPEG)]);
        }
        if let Some(app) = logo_of {
            self.on(&logo_url(app), "", vec![ok(PNG)]);
        }
    }

    pub fn urls(&self) -> Vec<String> {
        let requests = self.requests.lock().unwrap();
        requests.iter().map(|r| r.0.clone()).collect()
    }

    /// The images asked for, without the HEAD for the logo.
    pub fn image_gets(&self) -> Vec<String> {
        let image = |url: &&String| !url.contains(".steampowered.com/") && !url.starts_with(PICS);
        let gets = self.gets.lock().unwrap();
        gets.iter().filter(image).cloned().collect()
    }

    fn respond(&self, url: &str, options: Options) -> Response {
        let entry = (url.to_owned(), options.follow_redirects);
        self.requests.lock().unwrap().push(entry);
        let mut routes = self.routes.lock().unwrap();
        let route = routes
            .iter_mut()
            .filter(|r| url.starts_with(&r.prefix) && url.contains(&r.needle))
            .max_by_key(|r| r.prefix.len() + r.needle.len())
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
        self.gets.lock().unwrap().push(url.to_owned());
        Ok(self.respond(url, options))
    }

    fn head(&self, url: &str, options: Options) -> Result<u16, TransportError> {
        Ok(self.respond(url, options).status)
    }
}

/// The fixtures' stand-in for Steam's PICS: each answer is a trimmed app info document in the
/// mirror's shape (`{"status": "success", "data": {"<appid>": {...}}}`), so the fixture files
/// stay as they are.
impl AppInfoSource for FixtureTransport {
    fn app_info(&self, app_id: u32) -> Result<Option<Value>, AppInfoError> {
        let url = format!("{PICS}{app_id}");
        let options = Options {
            timeout: Duration::from_secs(10),
            follow_redirects: true,
            max_body: MAX_API_BODY,
        };
        let answer = self.respond(&url, options);
        if !(200..300).contains(&answer.status) {
            return Err(AppInfoError);
        }
        let body: Value = serde_json::from_slice(&answer.body).map_err(|_| AppInfoError)?;
        if body.get("status").and_then(Value::as_str) != Some("success") {
            return Err(AppInfoError);
        }
        let data = body
            .get("data")
            .and_then(Value::as_object)
            .ok_or(AppInfoError)?;
        match data.get(&app_id.to_string()) {
            Some(app) if app.is_object() => Ok(Some(app.clone())),
            Some(_) => Err(AppInfoError),
            None => Ok(None),
        }
    }
}

fn logo_url(app: u32) -> String {
    format!("{CDN}{app}/logo.png")
}

/// Everything about Terraria, app 105600.
pub fn terraria() -> FixtureTransport {
    let transport = FixtureTransport::default();
    transport.page(105600, vec![ok(fixture("105600/appdetails.json"))]);
    transport.item(105600, vec![ok(fixture("105600/getitems.json"))]);
    transport.dlc(409210, vec![ok(fixture("105600/getitems_dlc.json"))]);
    transport.achievements(105600, vec![ok(fixture("105600/achievements.json"))]);
    transport.logo(105600, 200);
    transport.appinfo(105600, vec![ok(fixture("105600/steamcmd.json"))]);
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
    transport.appinfo(504230, vec![ok(fixture("504230/steamcmd.json"))]);
    transport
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
    output_with(transport, &NoSleep::default(), line)
}

pub fn output_with<T: Transport + AppInfoSource + Sync>(
    transport: &T,
    clock: &(dyn Clock + Sync),
    line: &str,
) -> String {
    let mut written = Vec::new();
    serve_with(line.as_bytes(), &mut written, clock, transport, transport).unwrap();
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

/// The `result` of a `describe` with `dir` as the data folder.
pub fn describe_in(transport: &FixtureTransport, app: u32, language: &str, dir: &DataDir) -> Value {
    let line = request(params(&format!("steam:{app}"), language, &dir.0));
    result(exchange(transport, &line))
}
