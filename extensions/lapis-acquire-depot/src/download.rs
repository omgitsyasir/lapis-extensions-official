//! The download phase: `steam-depot-downloader-mod` with verify/update reuse, chunk-level
//! resume, cancellation, and progress mapped onto the sidecar wire and `driverState`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use steam_depot_downloader_mod::{CdnServer, DepotDownloader, DownloadRequest, ProgressEvent};
use tokio::sync::watch;

use crate::bundle::hex_key;
use crate::config::Config;
use crate::error::{DepotError, Result};
use crate::wire::Wire;

/// One depot selected for this job: its manifest bytes, its key, and its uncompressed size.
#[derive(Debug, Clone)]
pub struct SelectedDepot {
    pub depot_id: u32,
    pub manifest_id: String,
    pub key: [u8; 32],
    pub data: Vec<u8>,
    pub bytes: u64,
}

/// Resume state persisted through the host's `driverState` notification.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct DriverState {
    pub completed_depots: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
}

impl DriverState {
    pub fn parse(raw: Option<&str>) -> Self {
        raw.map(str::trim)
            .filter(|text| !text.is_empty())
            .and_then(|text| serde_json::from_str::<DriverState>(text).ok())
            .unwrap_or_default()
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| "{}".to_owned())
    }

    pub fn mark_completed(&mut self, depot_id: u32, manifest_id: &str) {
        self.completed_depots
            .insert(depot_id.to_string(), manifest_id.to_owned());
    }

    pub fn is_completed(&self, depot: &SelectedDepot) -> bool {
        self.completed_depots
            .get(&depot.depot_id.to_string())
            .is_some_and(|manifest| manifest == &depot.manifest_id)
    }
}

/// Builds the downloader, honouring the optional custom CDN server list (e.g. a Lancache).
pub fn build_downloader(config: &Config) -> Result<DepotDownloader> {
    let entries = config.cdn_server_list();
    let mut builder = DepotDownloader::builder();
    if !entries.is_empty() {
        let mut servers = Vec::with_capacity(entries.len());
        for raw in entries {
            let (https, address) = if let Some(rest) = raw.strip_prefix("https://") {
                (true, rest.trim_end_matches('/').to_owned())
            } else {
                let rest = raw.strip_prefix("http://").unwrap_or(&raw);
                (false, rest.trim_end_matches('/').to_owned())
            };
            let server = if https {
                CdnServer::https(&address)
            } else {
                CdnServer::http(&address)
            }
            .map_err(|err| {
                DepotError::new(
                    "depot.invalid-cdn",
                    format!("invalid CDN server '{raw}': {err}"),
                    false,
                )
            })?;
            servers.push(server);
        }
        builder = builder.cdn_servers(servers);
    }
    builder.build().map_err(|err| {
        DepotError::new(
            "depot.download-failed",
            format!("could not create the downloader: {err}"),
            true,
        )
    })
}

/// Human-readable binary size (`12.5 MB`); used in log lines.
pub fn human_bytes(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = bytes as f64;
    let mut index = 0;
    while value >= 1024.0 && index < UNITS.len() - 1 {
        value /= 1024.0;
        index += 1;
    }
    if index == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[index])
    }
}

fn cancelled_error() -> DepotError {
    DepotError::new("depot.cancelled", "transfer cancelled", true)
}

/// Resolves when the host asked to cancel. The end of stdin (sender dropped) is not a
/// cancel, so a closed channel waits forever instead of waking the loop.
async fn cancel_requested(cancel: &mut watch::Receiver<bool>) {
    loop {
        if *cancel.borrow() {
            return;
        }
        if cancel.changed().await.is_err() {
            std::future::pending::<()>().await;
        }
    }
}

/// Runs the download for the depots not already completed in an earlier attempt. Persists
/// `driverState` after every completed depot; returns `depot.cancelled` when the host asks
/// to stop and `depot.download-failed` when any depot failed.
#[allow(clippy::too_many_arguments)]
pub async fn download_depots(
    config: &Config,
    app_id: u32,
    staging_dir: &Path,
    selected: &[SelectedDepot],
    driver_state: &mut DriverState,
    wire: &Wire,
    cancel: &mut watch::Receiver<bool>,
) -> Result<()> {
    if *cancel.borrow() {
        return Err(cancelled_error());
    }
    let total_bytes: u64 = selected.iter().map(|depot| depot.bytes).sum();
    let skipped: HashSet<u32> = selected
        .iter()
        .filter(|depot| driver_state.is_completed(depot))
        .map(|depot| depot.depot_id)
        .collect();
    let base_done: u64 = selected
        .iter()
        .filter(|depot| skipped.contains(&depot.depot_id))
        .map(|depot| depot.bytes)
        .sum();
    let mut request_depots: Vec<(Vec<u8>, String)> = Vec::new();
    for depot in selected {
        if skipped.contains(&depot.depot_id) {
            wire.log(format!(
                "Depot {} (manifest {}) already completed; skipping",
                depot.depot_id, depot.manifest_id
            ));
        } else {
            request_depots.push((depot.data.clone(), hex_key(&depot.key)));
        }
    }
    wire.progress(base_done, (total_bytes > 0).then_some(total_bytes), None);
    if request_depots.is_empty() {
        return Ok(());
    }

    let downloader = build_downloader(config)?;
    let request = DownloadRequest::builder()
        .app_id(app_id)
        .depots(request_depots)
        .output_dir(staging_dir)
        .max_downloads(config.concurrency.clamp(1, 64) as usize)
        .build()
        .map_err(|err| {
            DepotError::new(
                "depot.bad-request",
                format!("invalid download request: {err}"),
                false,
            )
        })?;
    wire.log(format!(
        "Downloading {} depot(s) with the native Rust downloader -> {}",
        selected.len() - skipped.len(),
        staging_dir.display()
    ));
    let mut handle = downloader.download(request);
    let token = handle.cancellation_token();
    if *cancel.borrow() {
        token.cancel();
    }

    let started = Instant::now();
    let mut depot_done: HashMap<u32, u64> = HashMap::new();
    let mut depot_totals: HashMap<u32, u64> = selected
        .iter()
        .map(|depot| (depot.depot_id, depot.bytes))
        .collect();
    let mut file_progress: HashMap<(u32, PathBuf), u64> = HashMap::new();
    let mut position: HashMap<u32, usize> = selected
        .iter()
        .enumerate()
        .map(|(index, depot)| (depot.depot_id, index + 1))
        .collect();
    let manifest_of: HashMap<u32, String> = selected
        .iter()
        .map(|depot| (depot.depot_id, depot.manifest_id.clone()))
        .collect();

    let mut keepalive = tokio::time::interval_at(
        tokio::time::Instant::now() + Duration::from_secs(30),
        Duration::from_secs(30),
    );
    keepalive.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    let report_content =
        |depot_done: &HashMap<u32, u64>, file_progress: &HashMap<(u32, PathBuf), u64>| -> u64 {
            let finished: u64 = depot_done.values().sum();
            let current: u64 = file_progress.values().sum();
            base_done
                .saturating_add(finished)
                .saturating_add(current)
                .min(total_bytes.max(base_done))
        };
    let report = |done: u64, wire: &Wire| {
        let elapsed = started.elapsed().as_secs_f64();
        let rate = (elapsed > 0.4 && done > base_done).then(|| (done - base_done) as f64 / elapsed);
        wire.progress(done, (total_bytes > 0).then_some(total_bytes), rate);
    };

    loop {
        let event = tokio::select! {
            event = handle.events().recv() => match event {
                Some(event) => event,
                None => break,
            },
            _ = keepalive.tick() => {
                wire.log("still working…");
                continue;
            }
            () = cancel_requested(cancel) => {
                wire.log("cancel received, stopping download");
                token.cancel();
                continue;
            }
        };
        match event {
            ProgressEvent::ManifestLoaded { .. } | ProgressEvent::ServerListLoaded { .. } => {}
            ProgressEvent::DepotStarted {
                depot_id,
                manifest_gid,
                files_total,
                bytes_total,
            } => {
                depot_totals.insert(depot_id, bytes_total);
                let index = position.remove(&depot_id).unwrap_or(0);
                wire.log(format!(
                    "[{index}/{}] Depot {depot_id} (manifest {}, gid {manifest_gid}, {files_total} files, {})",
                    selected.len(),
                    manifest_of.get(&depot_id).map(String::as_str).unwrap_or("?"),
                    human_bytes(bytes_total)
                ));
            }
            ProgressEvent::FileVerifying { .. } | ProgressEvent::FileStarted { .. } => {}
            ProgressEvent::ChunkCompleted {
                depot_id,
                path,
                file_bytes_completed,
                ..
            } => {
                file_progress.insert((depot_id, path), file_bytes_completed);
                report(report_content(&depot_done, &file_progress), wire);
            }
            ProgressEvent::FileCompleted {
                depot_id,
                path,
                depot_bytes_completed,
                ..
            } => {
                file_progress.remove(&(depot_id, path));
                depot_done.insert(depot_id, depot_bytes_completed);
                report(report_content(&depot_done, &file_progress), wire);
            }
            ProgressEvent::DepotCompleted { depot_id, .. } => {
                let manifest_id = manifest_of.get(&depot_id).cloned().unwrap_or_default();
                driver_state.mark_completed(depot_id, &manifest_id);
                wire.driver_state(driver_state.to_json());
                let bytes = depot_totals.get(&depot_id).copied().unwrap_or(0);
                depot_done.insert(depot_id, bytes);
                file_progress.retain(|(id, _), _| *id != depot_id);
                wire.log(format!(
                    "Depot {depot_id} complete (manifest {manifest_id})"
                ));
                report(report_content(&depot_done, &file_progress), wire);
            }
            ProgressEvent::DepotFailed { depot_id, error } => {
                let label = depot_id
                    .map(|id| format!("Depot {id}"))
                    .unwrap_or_else(|| "Depot".to_owned());
                wire.log(format!("{label} failed: {error}"));
            }
            ProgressEvent::Finished { .. } => break,
        }
    }

    match handle.join().await {
        Ok(report) if report.has_failures() => {
            let failures: Vec<String> = report
                .failed()
                .map(|depot| {
                    let label = depot
                        .depot_id
                        .map(|id| format!("depot {id}"))
                        .unwrap_or_else(|| "depot".to_owned());
                    format!(
                        "{label}: {}",
                        depot.error.as_deref().unwrap_or("unknown error")
                    )
                })
                .collect();
            Err(DepotError::new(
                "depot.download-failed",
                format!("download failed ({})", failures.join("; ")),
                true,
            ))
        }
        Ok(_) => {
            if *cancel.borrow() {
                return Err(cancelled_error());
            }
            wire.progress(total_bytes, (total_bytes > 0).then_some(total_bytes), None);
            Ok(())
        }
        Err(steam_depot_downloader_mod::Error::Cancelled) => {
            wire.driver_state(driver_state.to_json());
            Err(cancelled_error())
        }
        Err(err) => Err(DepotError::new(
            "depot.download-failed",
            format!("download failed: {err}"),
            true,
        )),
    }
}
