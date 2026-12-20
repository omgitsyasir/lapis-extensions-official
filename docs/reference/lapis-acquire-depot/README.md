# `lapis-acquire-depot` reference

Steam depot acquisition extension, version 0.1.0-beta.1. Kind `Acquisition`, capability
`acquisition:depot`. Behaviour and settings are in the crate
[README](../../../extensions/lapis-acquire-depot/README.md); this folder lists every public
surface in the [doc template](../README.md#doc-standard).

## Process model

- The host starts `bin/lapis-acquire-depot` (`.exe` on Windows) once per `acquire` request, with
  no arguments, as the [sidecar protocol][sidecar] describes.
- It reads one request line from stdin, writes `progress`/`log`/`driverState` notifications and
  exactly one response line to stdout. A `cancel` notification stops the download. A keepalive
  `log` line is written every 30 s while it works.
- Diagnostics go to stderr only. Keys, tokens, passwords and configured endpoint values are never
  logged.
- Settings come from `LAPIS_EXTENSION_CONFIG` (engine-written effective config, secrets overlaid
  from `LAPIS_EXTENSION_SECRETS`), with `<dataDir>/config.json` as a fallback when the variable is
  unset.

### `LAPIS_EXTENSION_DATA_DIR`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `C:\Users\you\AppData\Local\dev.lapis.launcher-gpui\extension-data\lapis-acquire-depot`

**Notes** Fallback for `dataDir` when the request leaves it empty; the local archive defaults to
`<dataDir>/archive`.

## Data folders

- `<dataDir>/archive/`: `index.json`, `apps/<appId>/meta.json`, `keys/depot.keys`,
  `manifests/<depotId>_<manifestId>.manifest`, `builds/<branch>-<buildId>.json` (local archive).
- `<stagingDir>/.DepotDownloader/`: the downloader's verify/update bookkeeping, carried into the
  install by the engine's commit so a later delta update can reuse chunks.
