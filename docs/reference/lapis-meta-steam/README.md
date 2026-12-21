# `lapis-meta-steam` reference

Steam metadata and achievement schema provider, version 0.8.0-beta.3. Kind `MetadataProvider`,
capability `metadata:steam`. Behaviour, endpoints and what each member of a description holds are
in the crate [README](../../../extensions/lapis-meta-steam/README.md); this folder lists every
public surface in the [doc template](../README.md#doc-standard).

## Process model

- The host starts `bin/lapis-meta-steam` (`.exe` on Windows) once per operation, with no
  arguments, as the [sidecar protocol][sidecar] describes.
- It reads one request line from stdin (at most 1 MiB; a longer line is cut and then fails to
  parse, `-32700`) and writes exactly one response line to stdout (at most 8 MiB without the
  newline, 1 MiB with it for `presenceText`; a larger answer becomes `steam.bad-response`). It sends no notifications.
- After the request it keeps reading stdin; a `cancel` notification ends the process at once
  with exit status 0 (`src/main.rs`).
- Logs and warnings go to stderr only. Messages never hold a URL, a key or file contents
  (`src/error.rs`), and no warning repeats a setting's value or a variable's contents.
- Settings come from the host config (see [Config](#config)), with the legacy
  `<dataDir>/config.json` as a fallback.

## Files in this folder

| File | Surfaces |
| :--- | :--- |
| [methods.md](methods.md) | `describe`, `search`, `discover`, `presenceText`, the `cancel` notification |
| [errors.md](errors.md) | JSON-RPC codes and `data.code` values |
| [manifest.md](manifest.md) | manifest `kind`, capability, permission, entry point, `configSchema` and its `webApiKey` and `saveHints` settings |

## Data folders

`dataDir` comes with every request. It is the extension's data folder,
`<lapis data root>/extension-data/lapis-meta-steam/`, and also the working directory.

- `<dataDir>/config.json`: legacy, still read by `describe` only (`src/config.rs`), after the
  host config, for [`webApiKey`](manifest.md#webapikey) and [`saveHints`](manifest.md#savehints)
  (see [Config](#config)). The file belongs to the extension; neither the engine nor the program
  ever writes, moves or deletes it. A missing file is silent.
- `<dataDir>/.lapis/extension-config.json`: the engine's file (since lapis-core
  v0.1.0-beta.7), written before every start and read-only; its path comes in
  [`LAPIS_EXTENSION_CONFIG`](#lapis_extension_config). Read by `describe` only, never written.
- `<dataDir>/cache/`: written and read by `search` and `discover` (`src/cache.rs`), and by
  `describe` for one file per app: the PICS app info behind `savePaths`, `configPathHints`
  and the library logo path, trimmed to `ufs` and `common.library_assets_full.library_logo`,
  kept 7 days, only when `dataDir` is an existing absolute folder and `saveHints` is on
  (failures are never kept). One file per request, `<16 hex digits>.json` (an FNV-1a hash of the
  request key). Files are written as `<name>.tmp-<pid>` and renamed; a leftover temporary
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

`describe` maps the game's Steam Cloud (UFS) rules from Steam's PICS app info (read directly
from Steam's Connection Manager over an anonymous session, like SteamCMD; no third-party
mirror) to `savePaths`:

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
`store: "steam"`. The tokens are those `lapis-saves` expands in lapis-core v0.1.0-beta.11:
`{InstallDir}` everywhere; `%USERPROFILE%`, `%APPDATA%`, `%LOCALAPPDATA%`, `%LOCALLOW%`,
`%DOCUMENTS%`, `%SAVEDGAMES%`, `%PROGRAMDATA%`, `%PUBLIC%` for Windows games (also under Wine or
Proton); `~`, `$HOME`, `$XDG_DATA_HOME`, `$XDG_CONFIG_HOME`, `$XDG_STATE_HOME` for native Linux
games; `{StoreUserId}` and `{StoreAccountId}` from the player's store identity. It expands no
home folder for native macOS games, so the macOS roots (`MacHome`, `MacAppSupport`,
`MacDocuments`) are left out. Rules the host would find too wide are left out; the check is held
to lapis-core's published `protocol/v1/fixtures/rules/too-wide.json` (vendored as
`fixtures/core/too-wide.json`) by `tests/too_wide.rs`. Every other rule, the network endpoint and the `saveHints` switch:
crate README, [Save path hints](../../../extensions/lapis-meta-steam/README.md#save-path-hints).

The same rules also give `configPathHints` (since 0.6.0-beta.1): the config-like files among them,
for the OS the program runs on, as suggestions `[{"rule": {"path", "snapshot": false},
"reason"}]` as the [sidecar protocol][sidecar] has them (lapis-core v0.1.0-beta.11), at most 32;
the files stay in `savePaths` as well.
Classification, what is left out and why `snapshot` is false: crate README,
[Config path hints](../../../extensions/lapis-meta-steam/README.md#config-path-hints).

## Config

The settings are declared in the manifest's [`configSchema`](manifest.md#the-configschema-member).
A host renders it as a form and stores values with lapis-core's `set_extension_config`. From
lapis-core v0.1.0-beta.7:

- **Secrets** (`webApiKey`, `format: "secret"`) go to the OS keychain, service
  `lapis-extension/lapis-meta-steam` (the id lowercased), account `/webApiKey`. They are never on
  disk. At each start the engine passes them in
  [`LAPIS_EXTENSION_SECRETS`](#lapis_extension_secrets). The program never reads the keychain.
- **Everything else** (`saveHints`) goes to `<dataDir>/.lapis/extension-config.json`, with
  secrets stripped and declared defaults filled in; its path comes in
  [`LAPIS_EXTENSION_CONFIG`](#lapis_extension_config).

Each setting is resolved on its own (`src/config.rs`, `src/config_source.rs`); the first source
that holds a usable value wins:

| Setting | 1st | 2nd | Last |
| :--- | :--- | :--- | :--- |
| `webApiKey` | `LAPIS_EXTENSION_SECRETS["/webApiKey"]` | `<dataDir>/config.json` `webApiKey` | no key |
| `saveHints` | the engine file's `saveHints` | `<dataDir>/config.json` `saveHints` | `true` |

A source holds a setting when its member is there and not `null` (an empty or whitespace-only
key counts as absent). `saveHints` has no `default` in the schema on purpose: the engine file
then holds it only when the player set it, so a legacy `saveHints: false` keeps working, and the
program applies `true` itself as the last step. A `webApiKey` in the engine file is ignored.

Leniency: nothing here fails a request or stops the program. Each of these gives one warning on
stderr and moves on to the next source: `LAPIS_EXTENSION_SECRETS` that is not UTF-8, not JSON,
not a JSON object or over 64 KiB; `LAPIS_EXTENSION_CONFIG` that is empty or names a file that is
missing, unreadable, not a JSON object or over 64 KiB; a legacy `config.json` that is unreadable,
not a JSON object or over 64 KiB; a member of the wrong type or a key that is not 32 hex digits.
A UTF-8 byte order mark is tolerated in both files. Warnings name the source (`LAPIS_EXTENSION_SECRETS`,
`the engine config file`, `config.json`) and the member, never a value or a file's contents. An
unset variable is silent.

### Migration notes for hosts

Only `webApiKey` needs migrating. A host that wrote `<dataDir>/config.json` before:

1. Read `webApiKey` from the legacy file.
2. Call `set_extension_config("lapis-meta-steam", {"webApiKey": "<key>"})`; core moves it into
   the keychain.
3. The legacy value may stay: `LAPIS_EXTENSION_SECRETS` wins over it. Clearing the key with
   `{"webApiKey": null}` does not stop the legacy fallback, so a host that wants the key gone
   also removes `webApiKey` from the legacy file.

`saveHints` needs no migration: the program still reads a legacy value when the engine file has
none. A host may copy it with `set_extension_config` so its form shows the real state.

## Environment

The `User-Agent` is fixed at compile time. Both variables below are set by lapis-core
v0.1.0-beta.7 and later (see [Process model][process]); with an older host neither is set and
only the legacy `config.json` is read.

### `LAPIS_EXTENSION_CONFIG`

**Since** 0.5.0-beta.2

**Params** The path of the engine's read-only config file,
`<dataDir>/.lapis/extension-config.json`: a JSON object of the stored config without secrets,
with declared defaults filled in (`{}` when nothing is stored).

**Result** n/a

**Errors** Empty, or naming a file that is missing, unreadable, not a JSON object or over 64 KiB:
one warning on stderr, and `saveHints` comes from the legacy `config.json` or defaults to `true`.

**Events** n/a

**Example** `LAPIS_EXTENSION_CONFIG=<lapis data root>/extension-data/lapis-meta-steam/.lapis/extension-config.json`,
holding `{"saveHints": false}`

**Notes** Read by `describe` only, for [`saveHints`](manifest.md#savehints); never written. See
[Config](#config).

### `LAPIS_EXTENSION_SECRETS`

**Since** 0.5.0-beta.2

**Params** A JSON object keyed by JSON pointer, `{"/webApiKey": "<32 hex digits>"}`. Set only
when at least one secret is stored. Only the member `"/webApiKey"` is read; other members are
ignored.

**Result** n/a

**Errors** Not UTF-8, not JSON, not a JSON object or over 64 KiB: one warning on stderr, and the
key comes from the legacy `config.json` if it has one. The variable's contents are never printed.

**Events** n/a

**Example** `LAPIS_EXTENSION_SECRETS={"/webApiKey":"<32 hex digits>"}`

**Notes** Read by `describe` only, for [`webApiKey`](manifest.md#webapikey). The engine fills it
from the OS keychain at each start; a host without a usable keychain starts the sidecar without
it. Never logged. See [Config](#config).

[sidecar]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.11/protocol/v1/lapis-extension-sidecar.md
[process]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.11/protocol/v1/lapis-extension-sidecar.md#process-model
