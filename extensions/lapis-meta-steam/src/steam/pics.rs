//! Direct PICS access: an anonymous logon to Steam's Connection Manager (what SteamCMD
//! does), one product-info request for the app, then the session is dropped. No third-party
//! mirror is asked.

use std::time::Duration;

use serde_json::{Map, Value};
use steam_client::utils::VdfValue;
use steam_client::{AppsEvent, LogOnDetails, SteamClient, SteamEvent, SteamOptions};

use super::appinfo::{AppInfoError, AppInfoSource};

/// The longest one lookup may take: the CM list, logon and the answer together.
const TIMEOUT: Duration = Duration::from_secs(15);
/// The longest wait for one event; the outer [`TIMEOUT`] still bounds the lookup.
const POLL: Duration = Duration::from_secs(2);

/// Steam's own PICS app info, read over an anonymous Connection Manager session.
pub(crate) struct CmSource;

impl AppInfoSource for CmSource {
    fn app_info(&self, app_id: u32) -> Result<Option<Value>, AppInfoError> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|_| AppInfoError)?;
        runtime.block_on(async move {
            match tokio::time::timeout(TIMEOUT, lookup(app_id)).await {
                Ok(result) => result,
                Err(_) => Err(AppInfoError),
            }
        })
    }
}

async fn lookup(app_id: u32) -> Result<Option<Value>, AppInfoError> {
    let mut client = SteamClient::new(SteamOptions {
        auto_relogin: false,
        save_app_tickets: false,
        ..SteamOptions::default()
    });
    let details = LogOnDetails {
        anonymous: true,
        ..LogOnDetails::default()
    };
    client.log_on(details).await.map_err(|_| AppInfoError)?;
    client
        .get_product_info(vec![app_id])
        .await
        .map_err(|_| AppInfoError)?;
    loop {
        let event = client
            .poll_event_timeout(POLL)
            .await
            .map_err(|_| AppInfoError)?;
        let Some(SteamEvent::Apps(AppsEvent::ProductInfoResponse {
            apps, unknown_apps, ..
        })) = event
        else {
            continue;
        };
        if unknown_apps.contains(&app_id) {
            return Ok(None);
        }
        let Some(app) = apps.get(&app_id) else {
            continue;
        };
        if app.missing_token {
            return Ok(None);
        }
        let Some(info) = app.app_info.as_ref() else {
            return Ok(None);
        };
        let root = info.get("appinfo").unwrap_or(info);
        return Ok(Some(to_json(root)));
    }
}

/// PICS text keeps lists as objects keyed `"0"`, `"1"`, ..., so the tree is carried as JSON
/// the way the rest of the crate reads it.
fn to_json(value: &VdfValue) -> Value {
    match value {
        VdfValue::String(text) => Value::String(text.clone()),
        VdfValue::Object(map) => Value::Object(
            map.iter()
                .map(|(key, child)| (key.clone(), to_json(child)))
                .collect::<Map<String, Value>>(),
        ),
        VdfValue::Array(items) => Value::Array(items.iter().map(to_json).collect()),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use steam_client::utils::vdf::parse_vdf;

    use super::*;
    use crate::steam::appinfo::parse;

    #[test]
    fn the_pics_text_tree_becomes_the_json_the_app_info_reads() {
        let raw = r#"
            "appid" "4150720"
            "common"
            {
                "name" "A game"
                "library_assets_full"
                {
                    "library_logo"
                    {
                        "image2x" { "english" "abc/logo_2x.png" }
                    }
                }
            }
            "ufs"
            {
                "savefiles"
                {
                    "0" { "root" "WinAppDataLocalLow" "path" "Vendor/Game/" "pattern" "*.sav" }
                    "1" { "root" "WinMyDocuments" "path" "Vendor/" "recursive" "1" }
                }
            }
        "#;
        let parsed = parse_vdf(raw).unwrap();
        let json = to_json(&parsed);
        assert_eq!(
            json.pointer("/common/name").and_then(Value::as_str),
            Some("A game")
        );
        assert_eq!(
            json.pointer("/common/library_assets_full/library_logo/image2x/english")
                .and_then(Value::as_str),
            Some("abc/logo_2x.png")
        );
        let ufs = parse(json.get("ufs").unwrap());
        assert_eq!(ufs.savefiles.len(), 2);
        assert_eq!(ufs.savefiles[0].pattern.as_deref(), Some("*.sav"));
        assert!(ufs.savefiles[1].recursive);
    }

    #[test]
    fn an_appinfo_wrapper_is_unwrapped_like_steam_sometimes_sends_it() {
        let raw = r#"
            "appinfo"
            {
                "appid" "105600"
                "common" { "name" "Terraria" }
            }
        "#;
        let parsed = parse_vdf(raw).unwrap();
        let root = parsed.get("appinfo").unwrap_or(&parsed);
        assert_eq!(
            to_json(root),
            json!({"appid": "105600", "common": {"name": "Terraria"}})
        );
    }
}
