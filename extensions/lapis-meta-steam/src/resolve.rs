//! Which endpoints are asked, and what a failure of each costs.
//!
//! The host throws away a `describe`'s log, so a partial answer looks like a whole one: a
//! passing failure of the store page or the achievements fails the whole request, while the
//! other sources only take away what they would have added.

use crate::achievement_source;
use crate::config::ApiKey;
use crate::description::{Description, Dlc};
use crate::error::Error;
use crate::http::Client;
use crate::language::steam_language;
use crate::map;
use crate::steam::store_items::Item;
use crate::steam::{appdetails, store_items};
use crate::wire::DescribeRequest;

/// How many apps one `GetItems` call asks about.
const BATCH: usize = 50;

pub(crate) fn describe(
    client: &Client<'_>,
    request: &DescribeRequest,
    key: Option<&ApiKey>,
) -> Result<Description, Error> {
    let app_id = request.app_id;
    let language = steam_language(&request.language);
    let data = appdetails::fetch(client, app_id, language)?;
    let item = game_item(client, app_id, language);
    let raw = achievement_source::fetch(client, app_id, language, data.as_ref(), key)?;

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
        logo: map::gallery::logo(app_id, logo),
        screenshots: map::gallery::screenshots(data.as_ref()),
        trailers: map::gallery::trailers(data.as_ref()),
        save_paths: Vec::new(),
        config_path_hints: Vec::new(),
    })
}

/// The game's item; `None` when Steam does not know it.
fn game_item(client: &Client<'_>, app_id: u32, language: &str) -> Result<Option<Item>, Error> {
    let items = store_items::fetch(client, &[app_id], language).inspect_err(left_out)?;
    Ok(items.into_iter().find(|i| i.id == app_id && i.found()))
}

pub(crate) fn left_out(error: &Error) {
    eprintln!("warning: part of the description is left out: {error}");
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
