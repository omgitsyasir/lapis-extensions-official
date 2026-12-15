//! Save path hints for `describe`: Steam's Steam Cloud rules, from the app info mirror at
//! api.steamcmd.net. An optional source: when it fails, only the hints are left out.

use crate::cache::Cache;
use crate::description::SavePath;
use crate::http::Client;
use crate::map::save_paths;
use crate::steam::appinfo;

/// The game's save path rules; empty when Steam keeps none or they could not be read.
pub(crate) fn hints(client: &Client<'_>, cache: Option<&Cache<'_>>, app_id: u32) -> Vec<SavePath> {
    match appinfo::fetch(client, cache, app_id) {
        Ok(Some(ufs)) => {
            let hints = save_paths::build(&ufs);
            if hints.left_out > 0 {
                eprintln!(
                    "warning: {} of Steam's save locations are left out",
                    hints.left_out
                );
            }
            hints.rules
        }
        Ok(None) => Vec::new(),
        Err(error) => {
            eprintln!("warning: save path hints are left out: {error}");
            Vec::new()
        }
    }
}
