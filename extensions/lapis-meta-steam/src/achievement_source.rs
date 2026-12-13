//! Where the achievements come from. With a Web API key the keyed endpoints are asked first;
//! the keyless one is used without a key, when the keyed ones fail, and for what they leave
//! blank.

use std::collections::HashMap;

use crate::config::ApiKey;
use crate::error::{Error, Key};
use crate::http::Client;
use crate::resolve::left_out;
use crate::steam::achievements::{self, Raw};
use crate::steam::appdetails::AppData;
use crate::steam::schema::{self, Failure};

pub(crate) fn fetch(
    client: &Client<'_>,
    app_id: u32,
    language: &str,
    data: Option<&AppData>,
    key: Option<&ApiKey>,
) -> Result<Vec<Raw>, Error> {
    let mut keyed_error = None;
    let mut key_part = key.map_or(Key::Absent, |_| Key::NotRefused);
    if let Some(key) = key {
        match schema::fetch(client, app_id, language, key) {
            Ok(mut raw) if !raw.is_empty() => {
                fill_blanks(client, app_id, language, &mut raw);
                return Ok(raw);
            }
            Ok(_) => {}
            Err(Failure::Refused) => {
                eprintln!(
                    "warning: Steam refused the Web API key in config.json; \
                     using the keyless endpoints"
                );
                key_part = Key::Refused;
            }
            Err(Failure::Other(error)) => {
                eprintln!(
                    "warning: the keyed achievements request failed ({error}); \
                     using the keyless endpoints"
                );
                keyed_error = Some(error);
            }
        }
    }
    match achievements::fetch(client, app_id, language) {
        Ok(raw) => return Ok(raw),
        Err(error) if error.retryable() => return Err(error),
        Err(error) => left_out(&error),
    }
    let total = data.and_then(|d| d.achievements.as_ref()).map(|a| a.total);
    if total.is_some_and(|t| t > 0) {
        // Trying again can help if the keyed request only failed in passing.
        return Err(match keyed_error {
            Some(error) if error.retryable() => error,
            _ => Error::AchievementsUnavailable { key: key_part },
        });
    }
    Ok(Vec::new())
}

fn blank(text: &str) -> bool {
    text.trim().is_empty()
}

/// The keyed schema leaves out the description of a hidden achievement, which the keyless
/// endpoint has. Only what is blank is taken from there.
fn fill_blanks(client: &Client<'_>, app_id: u32, language: &str, raw: &mut [Raw]) {
    let lacking = |a: &Raw| blank(&a.name) || blank(&a.description) || a.percent.is_none();
    if !raw.iter().any(lacking) {
        return;
    }
    let keyless = match achievements::fetch(client, app_id, language) {
        Ok(keyless) => keyless,
        Err(error) => return left_out(&error),
    };
    let keyless: HashMap<_, _> = keyless.iter().map(|a| (a.api_name.as_str(), a)).collect();
    for achievement in raw {
        let Some(other) = keyless.get(achievement.api_name.as_str()) else {
            continue;
        };
        if blank(&achievement.name) {
            achievement.name.clone_from(&other.name);
        }
        if blank(&achievement.description) {
            achievement.description.clone_from(&other.description);
        }
        if achievement.percent.is_none() {
            achievement.percent.clone_from(&other.percent);
        }
    }
}
