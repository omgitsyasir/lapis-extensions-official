//! Steam metadata and achievement schema provider: one `describe`, `search`, `discover` or
//! `presenceText` request in, one response line out. See `README.md`.

#![cfg_attr(
    not(test),
    deny(clippy::print_stdout, clippy::unwrap_used, clippy::expect_used)
)]

mod achievement_source;
mod cache;
pub mod config;
pub mod description;
pub mod error;
pub mod http;
pub mod http_ureq;
pub mod language;
mod map;
mod media;
mod presence;
mod resolve;
mod save_hints;
mod search;
mod steam;
mod text;
mod wire;

use std::io::{self, BufRead, Write};

use cache::Cache;
use http::{Client, Clock, Transport};
use language::steam_language;
use wire::{DescribeRequest, DiscoverRequest, Mode, Request, SearchRequest};

#[doc(hidden)]
pub use steam::appinfo::{AppInfoError, AppInfoSource};

/// Longer request lines than this are not read.
const MAX_REQUEST: u64 = 1024 * 1024;

/// Reads one request from `input` and writes its one response to `output`.
/// `clock` paces retries and the deadlines, and dates what is kept in the data folder. Image
/// files of a `describe` go into the request's `stagingDir`. PICS app info is read straight
/// from Steam's Connection Manager.
pub fn serve(
    input: impl BufRead,
    output: &mut dyn Write,
    clock: &(dyn Clock + Sync),
    transport: &(dyn Transport + Sync),
) -> io::Result<()> {
    serve_with(input, output, clock, transport, &steam::pics::CmSource)
}

/// [`serve`] with the PICS app info source replaced, for tests against fixtures.
#[doc(hidden)]
pub fn serve_with(
    input: impl BufRead,
    output: &mut dyn Write,
    clock: &(dyn Clock + Sync),
    transport: &(dyn Transport + Sync),
    app_info: &dyn AppInfoSource,
) -> io::Result<()> {
    let mut line = Vec::new();
    input.take(MAX_REQUEST).read_until(b'\n', &mut line)?;
    let bytes = match wire::parse(&line) {
        Err(failure) => wire::response::<()>(Err(failure)),
        Ok(Request::Describe(request)) => {
            let answer = describe(&request, clock, transport, app_info);
            wire::response(answer.map_err(Into::into))
        }
        Ok(Request::Search(request)) => {
            let answer = search(&request, clock, transport);
            wire::response(answer.map_err(Into::into))
        }
        Ok(Request::Discover(request)) => {
            let answer = discover(&request, clock, transport);
            wire::response(answer.map_err(Into::into))
        }
        Ok(Request::PresenceText(request)) => {
            // Keyless: the config (and its Web API key) is not read for this method.
            let answer = presence::presence_text(&request, clock, transport);
            wire::response_within(answer.map_err(Into::into), wire::MAX_PRESENCE_LINE)
        }
    };
    output.write_all(&bytes)?;
    output.flush()
}

/// Whether lapis-core's Rules would find a save rule too wide (`rules.tooWide`), as this
/// sidecar judges it before sending: `path`, its `workingDir` and its `include` patterns.
/// For tests against core's published fixture; not part of the program's surface.
#[doc(hidden)]
pub fn too_wide_for_tests(path: &str, working_dir: Option<&str>, include: &[String]) -> bool {
    map::save_rules::too_wide_placed(path, working_dir, include.is_empty())
}

fn describe(
    request: &DescribeRequest,
    clock: &(dyn Clock + Sync),
    transport: &(dyn Transport + Sync),
    app_info: &dyn AppInfoSource,
) -> Result<description::Description, error::Error> {
    let settings = config::load(&request.data_dir);
    let client = Client::new(transport, clock);
    // Only a folder the host made: a cache never creates the data folder itself.
    let dir = &request.data_dir;
    let cache = (dir.is_absolute() && dir.is_dir()).then(|| Cache::new(dir, clock));
    // The app info is asked once: the library logo's path is in it, and so are the save
    // rules. Only the save path hints keep it in the cache.
    let info_cache = cache.as_ref().filter(|_| settings.save_hints);
    let (mut description, info) = resolve::describe(
        &client,
        request,
        settings.key.as_ref(),
        info_cache,
        app_info,
    )?;
    if settings.save_hints {
        let hints = save_hints::hints(info.as_ref());
        description.save_paths = hints.save_paths;
        description.config_path_hints = hints.config_path_hints;
    }
    if let Some(staging_dir) = &request.staging_dir {
        media::stage(&mut description, staging_dir, transport, clock);
    }
    Ok(description)
}

fn search(
    request: &SearchRequest,
    clock: &dyn Clock,
    transport: &dyn Transport,
) -> Result<search::SearchResult, error::Error> {
    let client = Client::new(transport, clock);
    let cache = Cache::new(&request.data_dir, clock);
    let language = steam_language(&request.language);
    search::find::search(&cache, &client, &request.query, request.limit, language)
}

fn discover(
    request: &DiscoverRequest,
    clock: &dyn Clock,
    transport: &dyn Transport,
) -> Result<Discovered, error::Error> {
    let client = Client::new(transport, clock);
    let cache = Cache::new(&request.data_dir, clock);
    let language = steam_language(&request.language);
    match request.mode {
        Mode::Tags => search::discover::tags(&cache, &client, language).map(Discovered::Tags),
        Mode::ByTag { tag_id, limit } => {
            search::discover::by_tag(&cache, &client, tag_id, limit, language)
                .map(Discovered::Candidates)
        }
    }
}

/// What a `discover` found, by its mode.
#[derive(serde::Serialize)]
#[serde(untagged)]
enum Discovered {
    Tags(search::TagsResult),
    Candidates(search::SearchResult),
}
