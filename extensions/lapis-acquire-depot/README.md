# lapis-acquire-depot

Official Lapis `Acquisition` extension (`acquisition:depot`) for Steam depot content, written
in Rust. It replaces the old Go `lapis-depot` + .NET `DepotDownloaderMod` pair with one
sidecar binary that embeds [`steam-depot-downloader-mod`](https://crates.io/crates/steam-depot-downloader-mod)
(a Rust port of DepotDownloaderMod's manifest + key mode). No .NET runtime, no child process.

## What it does

- **No manifest sources ship with Lapis.** `manifest_url_templates` is empty by default; add
  your own endpoints in Extensions → Lapis Depot → Configure (`{appId}` is replaced with the
  Steam App ID). An old settings file's sources are never deleted.
- **Steam PICS metadata** (`api.steamcmd.net`) filters depots by OS, architecture, language and
  DLC, and supplies official launch entries for launch-action discovery (with a local `.exe`
  heuristic fallback when metadata is unavailable).
- **Manifest bundles** from your endpoints are parsed for `.lua` keys/tokens, `key.vdf`, and
  `*.manifest` files. Optional fallbacks: SteamTools key service (off by default) and
  HubcapManifest (only when an API key is configured).
- **Native downloader**: `steam-depot-downloader-mod` handles chunk download, decryption,
  decompression (LZMA/zstd/zip), Adler-32 verification, cancellation, and **verify/update
  reuse**: a re-run re-verifies chunk-by-chunk and only fetches missing/corrupt chunks; a new
  manifest fetches only changed chunks and leaves unrelated files alone.
- **Delta updates**: `acquire` accepts the additive fields `mode` (`full`/`delta`),
  `existingInstallDir` and `installedVersion`. In delta mode the existing install is read-only:
  the files listed in the new manifests plus `.DepotDownloader/` bookkeeping are copied into
  the staging folder, and the downloader updates them in place. Files no longer in any manifest
  are not copied. Unchanged depots are reported in the label (`N updated`).
- **Per-job selection**: `selection` overrides branch, OS, arch, language, DLC inclusion
  (`includeDlc`, `dlcIds`) and depot allow-list (`depotIds`) for one job.
- **Resume**: completed depots are persisted through `driverState` and skipped on a retry.
- **Version report**: `content.version` carries `buildId`, `branch`, `label`, `updatedAt` and
  the installed `depots` (`depotId`/`manifestId` pairs).
- **Local archive** (opt-in, on by default): pulled bundles are saved under
  `<dataDir>/archive` (`index.json`, `apps/<appId>/meta.json`, `keys/depot.keys`,
  `manifests/<depot>_<manifest>.manifest`, `builds/...`) and reused while they match the PICS
  manifest ids.
- **Custom CDN servers**: `cdn_servers` takes comma-separated `host[:port]` caches (e.g. a
  Lancache); `https://` forces TLS. Empty uses Steam's content server directory.

## Settings (configSchema)

`manifest_url_templates`, `use_steamtools_fallback`, `branch`, `branch_password` (secret),
`os`, `osarch`, `language`, `all_languages`, `include_dlc`, `concurrency`, `custom_auth_header`
(secret), `hubcap_api_key` (secret), `cdn_servers`, `archive_enabled`, `archive_dir`.

Not carried over from the Go extension: `depot_downloader_path` (no .NET binary),
`steam_username`/`steam_password`/`login_id` (the native engine is offline manifest+key), and
the remote Forgejo/S3 archive fields (local archive only in this version).

## License

The extension links `steam-depot-downloader-mod` (GPL-2.0-only, a behavioral port of GPL-2.0
DepotDownloader), so this extension is distributed under **GPL-2.0-only** (`LICENSE`).
`steam-protobuf-rs` and the remaining dependencies are MIT/Apache-2.0/BSD.
