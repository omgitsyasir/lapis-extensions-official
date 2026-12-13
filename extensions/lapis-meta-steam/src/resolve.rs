//! Which endpoints are asked, and what a failure of each costs.
//!
//! The host throws away a `describe`'s log, so a partial answer looks like a whole one: a
//! passing failure of the store page or the achievements fails the whole request, while the
//! other sources only take away what they would have added.

use crate::config::ApiKey;
use crate::description::{Description, Dlc};
use crate::error::Error;
use crate::http::Client;
use crate::language::steam_language;
use crate::map;
use crate::steam::achievements::Raw;
use crate::steam::appdetails::AppData;
use crate::steam::store_items::Item;
use crate::steam::{achievements, appdetails, schema, store_items};
use crate::wire::Request;

/// How many apps one `GetItems` call asks about.
const BATCH: usize = 50;

pub(crate) fn describe(
    client: &Client<'_>,
    request: &Request,
    key: Option<&ApiKey>,
) -> Result<Description, Error> {
    let app_id = request.app_id;
    let language = steam_language(&request.language);
    let data = appdetails::fetch(client, app_id, language)?;
    let item = game_item(client, app_id, language);
    let raw = game_achievements(client, app_id, language, data.as_ref(), key)?;

    let found = item.as_ref().ok().and_then(Option::as_ref);
    if data.is_none() && found.is_none() && raw.is_empty() {
        // Nothing may only mean that the other source did not answer.
        return Err(item.err().unwrap_or(Error::NotFound));
    }

    let dlc = data.as_ref().map(|d| dlc(client, &d.dlc, language));
    let logo_url = map::artwork::logo_url(app_id);
    let logo = client.head(&logo_url).is_ok_and(|status| status == 200);
    let assets = found.and_then(|i| i.assets.as_ref());
    Ok(Description {
        metadata: Some(map::metadata::build(app_id, data.as_ref(), found, language)),
        artwork: map::artwork::build(app_id, data.as_ref(), assets, logo),
        dlc: dlc.unwrap_or_default(),
        achievements: map::achievements::build(app_id, raw),
    })
}

/// The game's item; `None` when Steam does not know it.
fn game_item(client: &Client<'_>, app_id: u32, language: &str) -> Result<Option<Item>, Error> {
    let items = store_items::fetch(client, &[app_id], language).inspect_err(left_out)?;
    Ok(items.into_iter().find(|i| i.id == app_id && i.found()))
}

fn left_out(error: &Error) {
    eprintln!("warning: part of the description is left out: {error}");
}

fn game_achievements(
    client: &Client<'_>,
    app_id: u32,
    language: &str,
    data: Option<&AppData>,
    key: Option<&ApiKey>,
) -> Result<Vec<Raw>, Error> {
    match achievements::fetch(client, app_id, language) {
        Ok(raw) => return Ok(raw),
        Err(error) if error.retryable() => return Err(error),
        Err(error) => left_out(&error),
    }
    if let Some(key) = key {
        match schema::fetch(client, app_id, language, key) {
            Ok(Some(raw)) => return Ok(raw),
            Ok(None) => {}
            Err(error) if error.retryable() => return Err(error),
            Err(error) => left_out(&error),
        }
    }
    let total = data.and_then(|d| d.achievements.as_ref()).map(|a| a.total);
    if total.is_some_and(|t| t > 0) {
        return Err(Error::AchievementsUnavailable);
    }
    Ok(Vec::new())
}

/// The host only adds to a game's DLC, so a batch that fails is simply left out.
fn dlc(client: &Client<'_>, listed: &[u32], language: &str) -> Vec<Dlc> {
    let ids = map::dlc::ids(listed);
    let mut dlc = Vec::new();
    for batch in ids.chunks(BATCH) {
        match store_items::fetch(client, batch, language) {
            Ok(items) => dlc.extend(map::dlc::build(batch, &items)),
            Err(error) => left_out(&error),
        }
    }
    dlc
}
