//! `presenceText`: an app's rich presence text table in the asked language, with the English
//! one as a fallback, from Steam's keyless `GetAppRichPresenceLocalization`. Nothing is
//! cached here (the host caches), and the Web API key is never read for it.

mod limits;

use std::collections::BTreeMap;
use std::time::UNIX_EPOCH;

use serde::Serialize;

use crate::error::Error;
use crate::http::{Client, Clock, Transport};
use crate::language::steam_language;
use crate::steam::richpresence::{self, Table};
use crate::wire::PresenceTextRequest;

pub(crate) const FORMAT: &str = "steam-rich-presence";
/// How long the host may keep a table.
pub(crate) const MAX_AGE_SECONDS: u64 = 86_400;
/// The tag of the fallback table.
pub(crate) const FALLBACK_TAG: &str = "en";
/// Steam's name of the fallback language.
const ENGLISH: &str = "english";

/// The result of a `presenceText`.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PresenceText {
    format: &'static str,
    /// The tag as the host sent it.
    language: String,
    tokens: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    fallback: Option<PresenceTable>,
    fetched_at_ms: u64,
    max_age_seconds: u64,
}

/// The English table.
#[derive(Debug, Serialize)]
pub(crate) struct PresenceTable {
    language: &'static str,
    tokens: BTreeMap<String, String>,
}

/// Asks Steam once (with the client's retries) and keeps the result within the limits.
pub(crate) fn presence_text(
    request: &PresenceTextRequest,
    clock: &dyn Clock,
    transport: &dyn Transport,
) -> Result<PresenceText, Error> {
    let client = Client::new(transport, clock);
    let wanted = steam_language(&request.language);
    let mut tables = richpresence::fetch(&client, request.app_id, wanted)?;
    let tokens = take(&mut tables, wanted).map_or_else(BTreeMap::new, limits::trim_table);
    let fallback = if wanted == ENGLISH {
        None
    } else {
        take(&mut tables, ENGLISH)
            .map(limits::trim_table)
            .filter(|tokens| !tokens.is_empty())
            .map(|tokens| PresenceTable {
                language: FALLBACK_TAG,
                tokens,
            })
    };
    let mut text = PresenceText {
        format: FORMAT,
        language: request.language.clone(),
        tokens,
        fallback,
        fetched_at_ms: millis_since_epoch(clock),
        max_age_seconds: MAX_AGE_SECONDS,
    };
    limits::fit_line(&mut text);
    Ok(text)
}

/// The first table in `language`, ignoring case.
fn take(tables: &mut Vec<Table>, language: &str) -> Option<Table> {
    let at = tables
        .iter()
        .position(|t| t.language.eq_ignore_ascii_case(language))?;
    Some(tables.remove(at))
}

/// Whole milliseconds since the Unix epoch; 0 before it.
fn millis_since_epoch(clock: &dyn Clock) -> u64 {
    clock.wall().duration_since(UNIX_EPOCH).map_or(0, |since| {
        u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
    })
}
