//! Save path and config path hints for `describe`: Steam's Steam Cloud rules from the app
//! info already read for the game. An optional source: when it fails, only the hints are
//! left out.

use crate::description::{ConfigPathHint, SavePath};
use crate::map::{config_paths, save_paths};
use crate::steam::appinfo::AppInfo;

/// What one app info answer gives: both empty when Steam keeps no rules or they could not be
/// read.
#[derive(Default)]
pub(crate) struct StoreHints {
    pub save_paths: Vec<SavePath>,
    pub config_path_hints: Vec<ConfigPathHint>,
}

/// The game's save path rules and config path hints for this OS.
pub(crate) fn hints(info: Option<&AppInfo>) -> StoreHints {
    let Some(ufs) = info.and_then(|info| info.ufs.as_ref()) else {
        return StoreHints::default();
    };
    let saves = save_paths::build(ufs);
    if saves.left_out > 0 {
        eprintln!(
            "warning: {} of Steam's save locations are left out",
            saves.left_out
        );
    }
    let configs = config_paths::build(ufs, config_paths::current_os());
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
