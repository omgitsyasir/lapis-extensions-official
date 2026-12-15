# `lapis-meta-steam` reference

Steam metadata and achievement schema provider, version 0.3.0. Kind `MetadataProvider`,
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
| [manifest.md](manifest.md) | manifest `kind`, capability, permission, entry point, the `webApiKey` setting |

## Data folders

`dataDir` comes with every request. It is the extension's data folder,
`<lapis data root>/extension-data/lapis-meta-steam/`, and also the working directory.

- `<dataDir>/config.json`: read by `describe` only (`src/config.rs`), for the optional
  [`webApiKey`](manifest.md#webapikey). At most 64 KiB are read; a UTF-8 byte order mark is
  tolerated. A missing file means no key. A file that is not a JSON object, or a key that is not
  32 hex digits, is ignored with a warning on stderr that never repeats the contents.
- `<dataDir>/cache/`: written and read by `search` and `discover` only (`src/cache.rs`); never
  by `describe`. One file per Steam request, `<16 hex digits>.json` (an FNV-1a hash of the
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

## Environment

No runtime environment variable is read. The host clears the environment (see
[Process model][process]), so the Web API key comes only from `config.json`. The `User-Agent`
is fixed at compile time.

[sidecar]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.5/protocol/v1/lapis-extension-sidecar.md
[process]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.5/protocol/v1/lapis-extension-sidecar.md#process-model
