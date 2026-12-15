//! The optional settings, read from `config.json` in the data folder: a Web API key and
//! whether to send save path hints. The host clears the environment, so a file is the only
//! way in.

use std::fmt;
use std::fs::File;
use std::io::{ErrorKind, Read};
use std::path::Path;

use serde_json::{Map, Value};

const FILE: &str = "config.json";
const MAX_FILE: u64 = 64 * 1024;

/// A Steam Web API key. Its `Debug` form does not show it.
#[derive(Clone, PartialEq, Eq)]
pub struct ApiKey(String);

impl ApiKey {
    /// 32 hex digits.
    pub fn parse(text: &str) -> Option<Self> {
        let hex = text.len() == 32 && text.bytes().all(|b| b.is_ascii_hexdigit());
        hex.then(|| Self(text.to_owned()))
    }

    /// The key itself, for the one URL that needs it.
    pub(crate) fn reveal(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for ApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ApiKey(<hidden>)")
    }
}

/// What `<data_dir>/config.json` asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    /// A usable Web API key, if there is one.
    pub key: Option<ApiKey>,
    /// Whether `describe` also sends save path hints.
    pub save_hints: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            key: None,
            save_hints: true,
        }
    }
}

/// The settings in `<data_dir>/config.json`; the defaults without one. A file or a member that
/// is there but unusable is warned about without repeating anything in it, and each member is
/// judged on its own.
pub fn load(data_dir: &Path) -> Settings {
    let config = match read(&data_dir.join(FILE)) {
        Ok(Some(config)) => config,
        Ok(None) => return Settings::default(),
        Err(reason) => {
            eprintln!("warning: {FILE} is ignored: {reason}");
            return Settings::default();
        }
    };
    let key = key(&config).unwrap_or_else(|reason| {
        eprintln!("warning: webApiKey in {FILE} is ignored: {reason}");
        None
    });
    let save_hints = match config.get("saveHints") {
        None | Some(Value::Null) => true,
        Some(Value::Bool(on)) => *on,
        Some(_) => {
            eprintln!("warning: saveHints in {FILE} is not true or false; it is taken as true");
            true
        }
    };
    Settings { key, save_hints }
}

/// The JSON object in the file; `None` when there is no file.
fn read(path: &Path) -> Result<Option<Map<String, Value>>, &'static str> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err("it could not be opened"),
    };
    let mut bytes = Vec::new();
    file.take(MAX_FILE)
        .read_to_end(&mut bytes)
        .map_err(|_| "it could not be read")?;
    // Windows editors often start a file with a byte order mark.
    let text = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
    let config: Value = serde_json::from_slice(text).map_err(|_| "it is not JSON")?;
    let Value::Object(config) = config else {
        return Err("it is not a JSON object");
    };
    Ok(Some(config))
}

fn key(config: &Map<String, Value>) -> Result<Option<ApiKey>, &'static str> {
    const UNUSABLE: &str = "it is not 32 hex digits";
    match config.get("webApiKey") {
        // A settings page may write the member before there is a key.
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(key)) => match key.trim() {
            "" => Ok(None),
            key => ApiKey::parse(key).map(Some).ok_or(UNUSABLE),
        },
        Some(_) => Err(UNUSABLE),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_32_hex_digits_and_stays_hidden() {
        let fake = "0123456789abcdef".repeat(2);
        let key = ApiKey::parse(&fake).unwrap();
        assert_eq!(key.reveal(), fake);
        assert!(!format!("{key:?}").contains(&fake));
        assert!(ApiKey::parse(&fake[1..]).is_none());
        assert!(ApiKey::parse(&"g".repeat(32)).is_none());
    }

    /// Writes `config` to a folder of its own and loads it.
    fn loaded(name: &str, config: &Value) -> Settings {
        let dir = std::env::temp_dir().join(format!("lapis-config-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(FILE), config.to_string()).unwrap();
        let settings = load(&dir);
        std::fs::remove_dir_all(&dir).unwrap();
        settings
    }

    #[test]
    fn padding_is_trimmed_and_an_empty_key_is_none() {
        let fake = "0123456789abcdef".repeat(2);
        let read_key = |value: Value| {
            let config = serde_json::json!({"webApiKey": value, "other": 1});
            let Value::Object(config) = config else {
                unreachable!()
            };
            key(&config)
        };
        let padded = read_key(format!("  {fake}\r\n ").into());
        assert_eq!(padded, Ok(ApiKey::parse(&fake)));
        for none in [Value::from(""), Value::from("  "), Value::Null] {
            assert_eq!(read_key(none.clone()), Ok(None), "{none}");
        }
        for unusable in [Value::from(1), Value::from("abc")] {
            assert!(read_key(unusable.clone()).is_err(), "{unusable}");
        }
    }

    #[test]
    fn save_hints_are_on_unless_turned_off() {
        use serde_json::json;
        let cases = [
            (json!({"saveHints": false}), false),
            (json!({"saveHints": true}), true),
            (json!({"saveHints": null}), true),
            (json!({}), true),
            (json!({"saveHints": "no"}), true),
            (json!({"saveHints": false, "webApiKey": "bad"}), false),
        ];
        for (n, (config, expected)) in cases.into_iter().enumerate() {
            let settings = loaded(&format!("hints-{n}"), &config);
            assert_eq!(settings.save_hints, expected, "{config}");
            assert_eq!(settings.key, None, "{config}");
        }
        let fake = "0123456789abcdef".repeat(2);
        let both = loaded("both", &json!({"saveHints": "x", "webApiKey": fake}));
        assert_eq!(
            both,
            Settings {
                key: ApiKey::parse(&fake),
                save_hints: true
            }
        );
        let missing = std::env::temp_dir().join("lapis-config-no-such-folder");
        assert_eq!(load(&missing), Settings::default());
        assert!(Settings::default().save_hints);
    }
}
