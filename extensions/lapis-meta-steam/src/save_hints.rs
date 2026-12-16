//! Save path and config path hints for `describe`: Steam's Steam Cloud rules, from the app info
//! mirror at api.steamcmd.net. An optional source: when it fails, only the hints are left out.

use crate::cache::Cache;
use crate::description::{ConfigPathHint, SavePath};
use crate::http::Client;
use crate::map::{config_paths, save_paths};
use crate::steam::appinfo;

/// What one app info answer gives: both empty when Steam keeps no rules or they could not be
/// read.
#[derive(Default)]
pub(crate) struct StoreHints {
    pub save_paths: Vec<SavePath>,
    pub config_path_hints: Vec<ConfigPathHint>,
}

/// The game's save path rules and config path hints for this OS.
pub(crate) fn hints(client: &Client<'_>, cache: Option<&Cache<'_>>, app_id: u32) -> StoreHints {
    match appinfo::fetch(client, cache, app_id) {
        Ok(Some(ufs)) => {
            let saves = save_paths::build(&ufs);
            if saves.left_out > 0 {
                eprintln!(
                    "warning: {} of Steam's save locations are left out",
                    saves.left_out
                );
            }
            let configs = config_paths::build(&ufs, config_paths::current_os());
            if configs.left_out > 0 {
                eprintln!(
                    "warning: {} of Steam's config file locations are left out",
                    configs.left_out
                );
            }
            StoreHints {
                save_paths: saves.rules,
                config_path_hints: configs.hints,
            }
        }
        Ok(None) => StoreHints::default(),
        Err(error) => {
            eprintln!("warning: save path hints are left out: {error}");
            StoreHints::default()
        }
    }
}
