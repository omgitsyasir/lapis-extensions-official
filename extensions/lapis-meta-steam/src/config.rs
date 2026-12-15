//! The optional settings: a Web API key and whether to send save path hints.
//!
//! The host declares them in the manifest's `configSchema`. From lapis-core v0.1.0-beta.7 the
//! engine passes the key, a secret, in `LAPIS_EXTENSION_SECRETS` (a JSON object keyed by JSON
//! pointer) and everything else in the read-only file named by `LAPIS_EXTENSION_CONFIG`.
//! `config.json` in the data folder is still read, after those, for settings made before.
//! Each setting is judged on its own; nothing here ever repeats a value it was given.

use std::ffi::OsString;
use std::fmt;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

#[path = "config_source.rs"]
mod source;

use source::Member;

/// The variable that holds the secrets, by JSON pointer.
pub const SECRETS_ENV: &str = "LAPIS_EXTENSION_SECRETS";
/// The variable that names the engine's config file.
pub const CONFIG_ENV: &str = "LAPIS_EXTENSION_CONFIG";
/// The pointer of the key in [`SECRETS_ENV`].
const KEY_POINTER: &str = "/webApiKey";
/// The extension's own file in its data folder, from before the engine passed config.
const LEGACY_FILE: &str = "config.json";
const ENGINE_FILE: &str = "the engine config file";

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

/// What the settings ask for.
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

/// Where the settings may come from.
#[derive(Debug, Clone, Default)]
pub struct Sources {
    /// The value of [`SECRETS_ENV`], if it is set.
    pub secrets: Option<OsString>,
    /// The value of [`CONFIG_ENV`], if it is set.
    pub engine_config: Option<PathBuf>,
    /// The request's data folder, which may hold the legacy `config.json`.
    pub data_dir: PathBuf,
}

/// The settings for a request with data folder `data_dir`, from this process's environment
/// and the data folder. Problems are written to stderr as warnings.
pub fn load(data_dir: &Path) -> Settings {
    let sources = Sources {
        secrets: std::env::var_os("LAPIS_EXTENSION_SECRETS"),
        engine_config: std::env::var_os("LAPIS_EXTENSION_CONFIG").map(PathBuf::from),
        data_dir: data_dir.to_owned(),
    };
    let (settings, warnings) = resolve(&sources);
    for warning in warnings {
        eprintln!("warning: {warning}");
    }
    settings
}

/// The settings `sources` ask for, and what was wrong on the way.
///
/// `webApiKey`: [`SECRETS_ENV`]`["/webApiKey"]`, then `config.json`, then none.
/// `saveHints`: the engine file, then `config.json`, then `true`. A source holds a setting
/// when its member is there and not null; one that is there but unusable is warned about and
/// the next source is asked. An empty key counts as no key.
pub fn resolve(sources: &Sources) -> (Settings, Vec<String>) {
    let mut warnings = Vec::new();
    let secrets = sources
        .secrets
        .as_deref()
        .and_then(|text| match source::parse_secrets(text) {
            Ok(secrets) => Some(secrets),
            Err(reason) => {
                warnings.push(format!("{SECRETS_ENV} is ignored: {reason}"));
                None
            }
        });
    let engine = sources.engine_config.as_deref().and_then(|path| {
        let found = if path.as_os_str().is_empty() {
            Err("its path is empty")
        } else {
            source::read_object(path).and_then(|found| found.ok_or("it does not exist"))
        };
        found
            .map_err(|reason| warnings.push(format!("{ENGINE_FILE} is ignored: {reason}")))
            .ok()
    });
    let legacy =
        source::read_object(&sources.data_dir.join(LEGACY_FILE)).unwrap_or_else(|reason| {
            warnings.push(format!("{LEGACY_FILE} is ignored: {reason}"));
            None
        });

    let key = pick(
        [
            (SECRETS_ENV, KEY_POINTER, secrets.as_ref()),
            (LEGACY_FILE, "webApiKey", legacy.as_ref()),
        ],
        source::key_member,
        &mut warnings,
    );
    let save_hints = pick(
        [
            (ENGINE_FILE, "saveHints", engine.as_ref()),
            (LEGACY_FILE, "saveHints", legacy.as_ref()),
        ],
        source::hints_member,
        &mut warnings,
    );
    let settings = Settings {
        key,
        save_hints: save_hints.unwrap_or(true),
    };
    (settings, warnings)
}

/// A source's name, the member asked for, and what the source holds (if it was read).
type Asked<'a> = (&'a str, &'a str, Option<&'a Map<String, Value>>);

/// The first usable value of the sources asked, in order.
fn pick<T, const N: usize>(
    sources: [Asked<'_>; N],
    judge: fn(Option<&Value>) -> Member<T>,
    warnings: &mut Vec<String>,
) -> Option<T> {
    for (name, member, found) in sources {
        let Some(found) = found else { continue };
        match judge(found.get(member)) {
            Member::Absent => {}
            Member::Usable(value) => return Some(value),
            Member::Unusable(reason) => {
                warnings.push(format!("{member} in {name} is ignored: {reason}"));
            }
        }
    }
    None
}

#[cfg(test)]
#[path = "config_tests.rs"]
mod tests;
