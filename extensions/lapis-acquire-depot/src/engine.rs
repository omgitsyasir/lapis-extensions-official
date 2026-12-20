//! The `acquire` orchestrator: PICS metadata, manifest bundle resolution, depot selection,
//! delta baseline, the native downloader, launch actions and the version report.

use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use chrono::{SecondsFormat, Utc};
use tokio::sync::watch;

use crate::actions;
use crate::archive::{self, Archive};
use crate::bundle::{hex_key, Bundle, ManifestBlob};
use crate::config::Config;
use crate::delta;
use crate::download::{download_depots, DriverState, SelectedDepot};
use crate::error::{DepotError, Result};
use crate::fetch::{self, hubcap_template};
use crate::steaminfo::{self, AppInfo};
use crate::wire::{AcquireParams, AcquireResultContent, DepotRef, Selection, VersionPayload, Wire};

/// The per-job effective settings: `selection` overrides the extension-wide config.
#[derive(Debug, Clone)]
struct Effective {
    branch: String,
    os: String,
    osarch: String,
    language: String,
    all_languages: bool,
    include_dlc: bool,
    depot_ids: Option<HashSet<u32>>,
    dlc_ids: Option<HashSet<u32>>,
}

fn pick(override_: Option<&String>, fallback: &str) -> String {
    override_
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| fallback.trim().to_owned())
}

fn id_set(raw: &[String]) -> Option<HashSet<u32>> {
    let ids: HashSet<u32> = raw
        .iter()
        .filter_map(|value| value.trim().parse::<u32>().ok())
        .collect();
    (!ids.is_empty()).then_some(ids)
}

impl Effective {
    fn resolve(config: &Config, selection: Option<&Selection>) -> Self {
        let empty = Selection::default();
        let selection = selection.unwrap_or(&empty);
        Self {
            branch: pick(selection.branch.as_ref(), &config.branch),
            os: pick(selection.os.as_ref(), &config.os),
            osarch: pick(selection.osarch.as_ref(), &config.osarch),
            language: pick(selection.language.as_ref(), &config.language),
            all_languages: config.all_languages,
            include_dlc: selection.include_dlc.unwrap_or(config.include_dlc),
            depot_ids: id_set(&selection.depot_ids),
            dlc_ids: id_set(&selection.dlc_ids),
        }
    }

    /// PICS filtering, plus the optional DLC allow-list and explicit depot allow-list.
    fn allows(&self, blob: &ManifestBlob, app_info: Option<&AppInfo>) -> bool {
        if let Some(allowed) = &self.depot_ids {
            if !allowed.contains(&blob.depot_id) {
                return false;
            }
        }
        let Some(info) = app_info else {
            return true;
        };
        let Some(meta) = info.depots.get(&blob.depot_id) else {
            return true;
        };
        if meta.dlc_app_id != 0 {
            if let Some(dlcs) = &self.dlc_ids {
                if !dlcs.contains(&meta.dlc_app_id) {
                    return false;
                }
            }
        }
        steaminfo::should_download_depot(
            Some(meta),
            &self.os,
            &self.osarch,
            &self.language,
            self.all_languages,
            self.include_dlc,
        )
    }
}

fn cancelled_error() -> DepotError {
    DepotError::new("depot.cancelled", "transfer cancelled", true)
}

fn check_cancel(cancel: &watch::Receiver<bool>) -> Result<()> {
    if *cancel.borrow() {
        Err(cancelled_error())
    } else {
        Ok(())
    }
}

fn preferred_manifests(app_info: Option<&AppInfo>, branch: &str) -> HashMap<u32, String> {
    let mut preferred = HashMap::new();
    if let Some(info) = app_info {
        for (depot_id, meta) in &info.depots {
            if let Some(gid) = meta.latest_manifests.get(branch) {
                if !gid.trim().is_empty() {
                    preferred.insert(*depot_id, gid.trim().to_owned());
                }
            }
        }
    }
    preferred
}

fn missing_keys(bundle: &Bundle) -> bool {
    bundle
        .manifests
        .iter()
        .any(|manifest| !bundle.keys.contains_key(&manifest.depot_id))
}

async fn fetch_with_fallbacks(
    client: &reqwest::Client,
    config: &Config,
    headers: &BTreeMap<String, String>,
    app_id: u32,
    branch: &str,
    wire: &Wire,
) -> std::result::Result<Bundle, String> {
    let templates = config.effective_templates();
    let mut fetched = fetch::fetch_manifest_bundle(client, &templates, headers, app_id, wire).await;
    if fetched.is_err() && !config.hubcap_api_key.is_empty() {
        wire.log("Public mirrors missed; trying HubcapManifest on-demand fallback…");
        let mut hubcap_headers = BTreeMap::new();
        hubcap_headers.insert(
            "Authorization".to_owned(),
            format!("Bearer {}", config.hubcap_api_key),
        );
        let templates = [hubcap_template().to_owned()];
        match fetch::fetch_manifest_bundle(client, &templates, &hubcap_headers, app_id, wire).await
        {
            Ok(mut bundle) => {
                bundle.source_name = "hubcapmanifest".to_owned();
                fetched = Ok(bundle);
            }
            Err(error) => {
                wire.log(format!("HubcapManifest fallback failed: {error}"));
            }
        }
    }
    let mut bundle = fetched?;
    if config.use_steamtools_fallback && missing_keys(&bundle) {
        wire.log("Some depots are missing keys in the bundle; querying SteamTools fallback…");
        match fetch::fetch_steamtools_keys(client, app_id, branch, wire).await {
            Ok((keys, tokens)) => {
                let mut added = 0usize;
                for (depot_id, key) in keys {
                    if let Entry::Vacant(slot) = bundle.keys.entry(depot_id) {
                        slot.insert(key);
                        added += 1;
                    }
                }
                for (app, token) in tokens {
                    bundle.app_tokens.entry(app).or_insert(token);
                }
                wire.log(format!(
                    "SteamTools fallback added {added} missing depot key(s)"
                ));
            }
            Err(error) => wire.log(format!(
                "SteamTools fallback failed (continuing with bundle keys): {error}"
            )),
        }
    }
    Ok(bundle)
}

fn depot_bytes(blob: &ManifestBlob, app_info: Option<&AppInfo>) -> u64 {
    if let Ok(manifest) = steam_depot_downloader_mod::DepotManifest::from_bytes(&blob.data) {
        let total = manifest.total_size_uncompressed();
        if total > 0 {
            return total;
        }
    }
    app_info
        .and_then(|info| info.depots.get(&blob.depot_id))
        .map(|meta| meta.max_size)
        .unwrap_or(0)
}

#[allow(clippy::too_many_arguments)]
async fn resolve_bundle(
    client: &reqwest::Client,
    config: &Config,
    app_id: u32,
    effective: &Effective,
    app_info: Option<&AppInfo>,
    data_dir: &Path,
    wire: &Wire,
    cancel: &watch::Receiver<bool>,
) -> Result<Bundle> {
    let archive = Archive::new(config.archive_dir_for(data_dir));
    let preferred = preferred_manifests(app_info, &effective.branch);
    let local = archive.load_local(app_id, &preferred);
    if let Some(bundle) = &local {
        if archive::is_fresh(bundle, app_info, &effective.branch) {
            wire.log(format!(
                "Using fresh local archive for AppID {app_id} (branch={})",
                effective.branch
            ));
            return Ok(bundle.clone());
        }
    }

    let mut headers = config.headers.clone();
    if !config.custom_auth_header.is_empty() {
        headers.insert(
            "Authorization".to_owned(),
            config.custom_auth_header.clone(),
        );
    }
    let has_sources = !config.effective_templates().is_empty() || !config.hubcap_api_key.is_empty();
    if !has_sources {
        if let Some(bundle) = local {
            wire.log("No manifest sources configured; using the archived manifests");
            return Ok(bundle);
        }
        return Err(DepotError::new(
            "depot.no-sources",
            format!("No manifest sources are configured for AppID {app_id}"),
            false,
        )
        .with_action(
            "Add your own manifest endpoint URLs in Extensions → Lapis Depot → Configure (use {appId} as the placeholder).",
        ));
    }

    check_cancel(cancel)?;
    let fetched =
        fetch_with_fallbacks(client, config, &headers, app_id, &effective.branch, wire).await;
    check_cancel(cancel)?;
    match fetched {
        Ok(bundle) => {
            if let Some(dir) = config.archive_dir_for(data_dir) {
                let archive = Archive::new(Some(dir));
                let build_id = app_info
                    .map(|info| info.build_id.clone())
                    .unwrap_or_default();
                if let Err(error) = archive.save_local(
                    app_id,
                    app_info.map(|info| info.name.as_str()).unwrap_or_default(),
                    &effective.branch,
                    &build_id,
                    &bundle,
                ) {
                    wire.log(format!(
                        "Warning: failed saving bundle to local archive: {error}"
                    ));
                }
            }
            Ok(bundle)
        }
        Err(error) => {
            if let Some(bundle) = local {
                wire.log("External mirrors failed; falling back to archived manifests");
                return Ok(bundle);
            }
            Err(DepotError::new(
                "depot.manifest-not-found",
                error,
                true,
            )
            .with_action(
                "Check your manifest endpoint URLs in Extensions → Lapis Depot → Configure, or try again later.",
            ))
        }
    }
}

/// Runs one `acquire` request. `Err` becomes the JSON-RPC error response with `data.code`.
pub async fn acquire(
    params: &AcquireParams,
    config: &Config,
    client: &reqwest::Client,
    wire: &Wire,
    cancel: &mut watch::Receiver<bool>,
) -> Result<AcquireResultContent> {
    let app_id = params.steam_app_id()?;
    let effective = Effective::resolve(config, params.selection.as_ref());
    check_cancel(cancel)?;

    let info = tokio::time::timeout(
        Duration::from_secs(15),
        steaminfo::fetch(client, app_id, &effective.branch),
    )
    .await;
    let app_info = match info {
        Ok(Ok(info)) => {
            wire.log(format!(
                "Fetched Steam appinfo ({} depots, buildId={})",
                info.depots.len(),
                info.build_id
            ));
            Some(info)
        }
        Ok(Err(error)) => {
            wire.log(format!(
                "Steam appinfo unavailable (continuing without metadata): {error}"
            ));
            None
        }
        Err(_) => {
            wire.log("Steam appinfo timed out (continuing without metadata)");
            None
        }
    };

    let data_dir = params.data_dir.clone().unwrap_or_else(|| {
        std::env::var_os("LAPIS_EXTENSION_DATA_DIR")
            .map(PathBuf::from)
            .unwrap_or_default()
    });
    let bundle = resolve_bundle(
        client,
        config,
        app_id,
        &effective,
        app_info.as_ref(),
        &data_dir,
        wire,
        cancel,
    )
    .await?;

    let keyed: Vec<ManifestBlob> = bundle
        .manifests
        .iter()
        .filter(|manifest| {
            let has_key = bundle.keys.contains_key(&manifest.depot_id);
            if !has_key {
                wire.log(format!(
                    "Skipping depot {} (no decryption key)",
                    manifest.depot_id
                ));
            }
            has_key
        })
        .cloned()
        .collect();
    if keyed.is_empty() {
        return Err(DepotError::new(
            "depot.no-depots",
            "no downloadable depots with matching keys found in bundle",
            false,
        ));
    }

    let candidates: Vec<ManifestBlob> = keyed
        .iter()
        .filter(|manifest| {
            effective
                .depot_ids
                .as_ref()
                .is_none_or(|allowed| allowed.contains(&manifest.depot_id))
        })
        .cloned()
        .collect();
    if candidates.is_empty() {
        return Err(DepotError::new(
            "depot.no-depots",
            "none of the requested depot ids exist in the manifest bundle",
            false,
        ));
    }
    let metadata_filtered: Vec<ManifestBlob> = candidates
        .iter()
        .filter(|manifest| effective.allows(manifest, app_info.as_ref()))
        .cloned()
        .collect();
    let mut selected_blobs = if metadata_filtered.is_empty() {
        wire.log(
            "Metadata filtering eliminated all keyed depots; falling back to all keyed depots",
        );
        candidates
    } else {
        if metadata_filtered.len() < candidates.len() {
            wire.log(format!(
                "Selected {}/{} keyed depots for os={} arch={} lang={} allLangs={} includeDLC={}",
                metadata_filtered.len(),
                candidates.len(),
                effective.os,
                effective.osarch,
                effective.language,
                effective.all_languages,
                effective.include_dlc
            ));
        }
        metadata_filtered
    };
    selected_blobs.sort_by(|a, b| {
        a.depot_id
            .cmp(&b.depot_id)
            .then_with(|| a.manifest_id.cmp(&b.manifest_id))
    });
    let selected: Vec<SelectedDepot> = selected_blobs
        .into_iter()
        .map(|blob| {
            let key = bundle
                .keys
                .get(&blob.depot_id)
                .copied()
                .unwrap_or([0u8; 32]);
            let bytes = depot_bytes(&blob, app_info.as_ref());
            SelectedDepot {
                depot_id: blob.depot_id,
                manifest_id: blob.manifest_id,
                key,
                data: blob.data,
                bytes,
            }
        })
        .collect();

    let mut driver_state = DriverState::parse(params.driver_state.as_deref());
    driver_state.source = Some(bundle.source_name.clone());
    driver_state.branch = Some(effective.branch.clone());

    // ---- Delta baseline (existing install is read-only) ----
    let existing = params
        .existing_install_dir
        .as_deref()
        .filter(|path| path.is_dir());
    let mode = params
        .mode
        .as_deref()
        .map(|value| value.trim().to_ascii_lowercase());
    let want_delta = match mode.as_deref() {
        Some("full") => false,
        Some("delta") => existing.is_some(),
        _ => existing.is_some(),
    };
    let installed: HashMap<u32, String> = params.installed_depots().into_iter().collect();
    let unchanged = selected
        .iter()
        .filter(|depot| installed.get(&depot.depot_id) == Some(&depot.manifest_id))
        .count();
    let mut delta_active = false;
    if want_delta {
        if let Some(existing_dir) = existing {
            let same = match (
                std::fs::canonicalize(existing_dir),
                std::fs::canonicalize(&params.staging_dir),
            ) {
                (Ok(a), Ok(b)) => a == b,
                _ => existing_dir == params.staging_dir,
            };
            if !same {
                let started = Instant::now();
                let listed: BTreeSet<String> = selected
                    .iter()
                    .flat_map(|depot| delta::manifest_file_list_bytes(&depot.data, &depot.key))
                    .collect();
                wire.log(format!(
                "Preparing delta baseline from the existing install ({} file(s) listed in the new manifests)",
                listed.len()
            ));
                let (source, target) = (existing_dir.to_path_buf(), params.staging_dir.clone());
                let listed_copy = listed.clone();
                match tokio::task::spawn_blocking(move || {
                    delta::seed_baseline(&source, &target, &listed_copy)
                })
                .await
                {
                    Ok(seed) => {
                        delta_active = true;
                        wire.log(format!(
                        "Delta baseline: reused {} file(s) ({}), {} file(s) not in the old install, {} unsafe path(s) skipped, in {:.1}s; {} depot(s) unchanged",
                        seed.copied_files,
                        crate::download::human_bytes(seed.copied_bytes),
                        seed.missing_files,
                        seed.skipped_unsafe,
                        started.elapsed().as_secs_f64(),
                        unchanged
                    ));
                    }
                    Err(error) => {
                        wire.log(format!(
                            "Delta baseline copy failed (continuing with a full download): {error}"
                        ));
                    }
                }
            }
        }
    }
    check_cancel(cancel)?;

    download_depots(
        config,
        app_id,
        &params.staging_dir,
        &selected,
        &mut driver_state,
        wire,
        cancel,
    )
    .await?;
    check_cancel(cancel)?;
    wire.driver_state(driver_state.to_json());

    let effective_title = if params.title.trim().is_empty() {
        app_info
            .as_ref()
            .map(|info| info.name.clone())
            .unwrap_or_default()
    } else {
        params.title.trim().to_owned()
    };
    let discovered_actions = actions::discover(
        &params.staging_dir,
        &effective_title,
        app_info.as_ref(),
        &effective.os,
    );

    let first_manifest = selected
        .first()
        .map(|depot| depot.manifest_id.clone())
        .unwrap_or_default();
    let label = if delta_active {
        format!(
            "manifest {} ({} depots, {} updated)",
            first_manifest,
            selected.len(),
            selected.len().saturating_sub(unchanged)
        )
    } else {
        format!("manifest {} ({} depots)", first_manifest, selected.len())
    };
    let version = VersionPayload {
        build_id: app_info
            .as_ref()
            .map(|info| info.build_id.trim().to_owned())
            .filter(|id| !id.is_empty()),
        branch: Some(effective.branch.clone()),
        label: Some(label),
        updated_at: Some(Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true)),
        depots: selected
            .iter()
            .map(|depot| DepotRef {
                depot_id: depot.depot_id.to_string(),
                manifest_id: depot.manifest_id.clone(),
            })
            .collect(),
    };
    Ok(AcquireResultContent {
        version: Some(version),
        actions: discovered_actions,
    })
}

/// Lowercase hex key helper used by tests and callers.
pub fn key_hex(key: &[u8; 32]) -> String {
    hex_key(key)
}
