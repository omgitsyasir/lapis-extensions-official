# `lapis-meta-steam` reference

Steam metadata and achievement schema provider, version 0.5.0-beta.1. Kind `MetadataProvider`,
capability `metadata:steam`. Behaviour, endpoints and what each member of a description holds are
in the crate [README](../../../extensions/lapis-meta-steam/README.md); this folder lists every
public surface in the [doc template](../README.md#doc-standard).

## Process model

- The host starts `bin/lapis-meta-steam` (`.exe` on Windows) once per operation, with no
  arguments, as the [sidecar protocol][sidecar] describes.
- It reads one request line from stdin (at most 1 MiB; a longer line is cut and then fails to
  parse, `-32700`) and writes exactly one response line to stdout (at most 8 MiB without the
  newline; a larger answer becomes `steam.bad-response`). It sends no notifications.
- After the request it keeps reading stdin; a `cancel` notification ends the process at once
  with exit status 0 (`src/main.rs`).
- Logs and warnings go to stderr only. Messages never hold a URL, a key or file contents
  (`src/error.rs`).

## Files in this folder

| File | Surfaces |
| :--- | :--- |
| [methods.md](methods.md) | `describe`, `search`, `discover`, the `cancel` notification |
| [errors.md](errors.md) | JSON-RPC codes and `data.code` values |
| [manifest.md](manifest.md) | manifest `kind`, capability, permission, entry point, the `webApiKey` and `saveHints` settings |

## Data folders

`dataDir` comes with every request. It is the extension's data folder,
`<lapis data root>/extension-data/lapis-meta-steam/`, and also the working directory.

- `<dataDir>/config.json`: read by `describe` only (`src/config.rs`), for the optional
  [`webApiKey`](manifest.md#webapikey) and [`saveHints`](manifest.md#savehints). At most 64 KiB
  are read; a UTF-8 byte order mark is tolerated. A missing file means no key and hints on. A
  file that is not a JSON object is ignored, a key that is not 32 hex digits drops only the key,
  and a `saveHints` that is not a boolean is taken as `true`; each with a warning on stderr that
  never repeats the contents.
- `<dataDir>/cache/`: written and read by `search` and `discover` (`src/cache.rs`), and by
  `describe` for one file per app: the api.steamcmd.net app info trimmed to `ufs`, kept 7 days,
  only when `dataDir` is an existing absolute folder (failures are never kept). One file per Steam request, `<16 hex digits>.json` (an FNV-1a hash of the
  request address). Files are written as `<name>.tmp-<pid>` and renamed; a leftover temporary
  file older than one hour is removed. A file is used while younger than 24 hours (tag names),
  6 hours (tag lists and the games of a tag) or 30 minutes (a search and its `GetItems`
  enrichment). When the folder holds more than 500 entries the oldest are removed down to 400.
  Corrupt, foreign or future-dated files are ignored and replaced; a folder that cannot be
  written only costs the cache. Failed answers are never kept. The folder is safe to delete.
- `<stagingDir>/img/`: image files of a `describe` (`src/media/`), only when the request's
  `stagingDir` is an absolute path to an existing folder. Only HTTPS from Steam's image hosts,
  without redirects; PNG, JPEG, WebP, GIF or ICO; at most 8 MiB per artwork image or logo,
  2 MiB per trailer poster or DLC header, 1 MiB per achievement icon, 128 MiB and 2048 files in
  all, 60 seconds for all downloads. A failed image never fails the `describe`. Details:
  [crate README, "Image files"](../../../extensions/lapis-meta-steam/README.md#image-files).

## Save path hints

`describe` maps the game's Steam Cloud (UFS) rules from `api.steamcmd.net/v1/info/<appid>` (a
third-party public mirror of Steam's PICS app info, not Valve) to `savePaths`:

| UFS root | Token | `os` |
| :--- | :--- | :--- |
| `gameinstall` | `{InstallDir}` | all |
| `WinMyDocuments` | `%DOCUMENTS%` | windows |
| `WinAppDataRoaming` | `%APPDATA%` | windows |
| `WinAppDataLocal` | `%LOCALAPPDATA%` | windows |
| `WinAppDataLocalLow` | `%LOCALLOW%` | windows |
| `WinSavedGames` | `%SAVEDGAMES%` | windows |
| `LinuxHome` | `~` | linux |
| `LinuxXdgDataHome` | `$XDG_DATA_HOME` | linux |
| `LinuxXdgConfigHome` | `$XDG_CONFIG_HOME` | linux |

`{64BitSteamID}` becomes `{StoreUserId}` and `{Steam3AccountID}` `{StoreAccountId}`, with
`store: "steam"`. The tokens are those `lapis-saves` expands in lapis-core v0.1.0-beta.6:
`{InstallDir}` everywhere; `%USERPROFILE%`, `%APPDATA%`, `%LOCALAPPDATA%`, `%LOCALLOW%`,
`%DOCUMENTS%`, `%SAVEDGAMES%`, `%PROGRAMDATA%`, `%PUBLIC%` for Windows games (also under Wine or
Proton); `~`, `$HOME`, `$XDG_DATA_HOME`, `$XDG_CONFIG_HOME`, `$XDG_STATE_HOME` for native Linux
games; `{StoreUserId}` and `{StoreAccountId}` from the player's store identity. It expands no
home folder for native macOS games, so the macOS roots (`MacHome`, `MacAppSupport`,
`MacDocuments`) are left out. Every other rule, the network endpoint and the `saveHints` switch:
crate README, [Save path hints](../../../extensions/lapis-meta-steam/README.md#save-path-hints).

TODO (P3-core-03): config-path hints, once the core specifies `ConfigPathRule`.

## Environment

No runtime environment variable is read. The host clears the environment (see
[Process model][process]), so the Web API key comes only from `config.json`. The `User-Agent`
is fixed at compile time.

[sidecar]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.6/protocol/v1/lapis-extension-sidecar.md
[process]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.6/protocol/v1/lapis-extension-sidecar.md#process-model
