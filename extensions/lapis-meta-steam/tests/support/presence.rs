//! `presenceText`: the requests as lapis-core sends them and Steam's answers.

use std::path::{Path, PathBuf};

use lapis_meta_steam::http::Response;
use serde_json::{json, Value};

use super::{exchange, fixture, result, DataDir, FixtureTransport};

pub const PRESENCE: &str =
    "https://api.steampowered.com/ICommunityService/GetAppRichPresenceLocalization/v1/";
/// The longest response line, newline included.
pub const MAX_LINE: usize = 1024 * 1024;

/// A file below `fixtures/steam/presence/`.
pub fn recorded(name: &str) -> Vec<u8> {
    fixture(&format!("presence/{name}"))
}

/// The tokens of the first list in `language` of a fixture, as a JSON object.
pub fn recorded_tokens(name: &str, language: &str) -> Value {
    let answer: Value = serde_json::from_slice(&recorded(name)).unwrap();
    let lists = answer["response"]["token_lists"].as_array().unwrap();
    let list = lists.iter().find(|l| l["language"] == language).unwrap();
    let mut tokens = serde_json::Map::new();
    for token in list["tokens"].as_array().unwrap() {
        let name = token["name"].as_str().unwrap().to_owned();
        tokens.insert(name, token["value"].clone());
    }
    Value::Object(tokens)
}

fn no_data_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("no-such-data-dir")
}

fn request_line(external_id: &str, language: &str, data_dir: &Path) -> String {
    let request = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "presenceText",
        "params": {
            "protocolVersion": 1,
            "capability": "metadata:steam",
            "externalId": external_id,
            "language": language,
            "dataDir": data_dir,
        },
    });
    format!("{request}\n")
}

/// A `presenceText` request line with a data folder that does not exist.
pub fn presence_line(external_id: &str, language: &str) -> String {
    request_line(external_id, language, &no_data_dir())
}

/// A `presenceText` request line with `dir` as the data folder.
pub fn presence_line_in(external_id: &str, language: &str, dir: &DataDir) -> String {
    request_line(external_id, language, &dir.0)
}

/// Sets the answers to the presence tables of `app`.
pub fn on_presence(transport: &FixtureTransport, app: u32, answers: Vec<Response>) {
    transport.on(PRESENCE, &format!("?appid={app}&"), answers);
}

/// An answer of Steam with `lists` of (Steam language, tokens).
pub fn body(lists: &[(&str, Vec<(String, String)>)]) -> Vec<u8> {
    let token_lists: Vec<Value> = lists
        .iter()
        .map(|(language, tokens)| {
            let tokens: Vec<Value> = tokens
                .iter()
                .map(|(name, value)| json!({"name": name, "value": value}))
                .collect();
            json!({"language": language, "tokens": tokens})
        })
        .collect();
    let answer = json!({"response": {"appid": 440, "token_lists": token_lists}});
    answer.to_string().into_bytes()
}

/// `n` tokens with names of `name_len` bytes and values of `value_len` bytes, unique by
/// their number.
pub fn tokens(n: usize, name_len: usize, value_len: usize) -> Vec<(String, String)> {
    (0..n)
        .map(|i| {
            let number = format!("#{i:06}");
            let name = format!(
                "{number}{}",
                "n".repeat(name_len.saturating_sub(number.len()))
            );
            (name, "v".repeat(value_len))
        })
        .collect()
}

/// The `result` of a `presenceText` that must succeed.
pub fn presence(transport: &FixtureTransport, line: &str) -> Value {
    result(exchange(transport, line))
}
