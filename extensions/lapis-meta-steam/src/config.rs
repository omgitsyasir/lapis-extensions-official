//! The optional Web API key, read from `config.json` in the data folder. The host clears the
//! environment, so a file is the only way in.

use std::fmt;
use std::fs::File;
use std::io::{ErrorKind, Read};
use std::path::Path;

use serde_json::Value;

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

/// The key in `<data_dir>/config.json`, if there is a usable one. A file that is there but
/// unusable is warned about without repeating anything in it.
pub fn load_key(data_dir: &Path) -> Option<ApiKey> {
    match read(&data_dir.join(FILE)) {
        Ok(key) => key,
        Err(reason) => {
            eprintln!("warning: {FILE} is ignored: {reason}");
            None
        }
    }
}

fn read(path: &Path) -> Result<Option<ApiKey>, &'static str> {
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
    match config.get("webApiKey") {
        None => Ok(None),
        Some(key) => key
            .as_str()
            .and_then(ApiKey::parse)
            .map(Some)
            .ok_or("webApiKey is not 32 hex digits"),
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
}
