# `lapis-meta-steam` manifest and settings

Two manifest templates, [lapis-extension.windows.json](../../../extensions/lapis-meta-steam/lapis-extension.windows.json)
and [lapis-extension.linux.json](../../../extensions/lapis-meta-steam/lapis-extension.linux.json),
identical except for `platforms` and the `.exe` of the entry point:

| Field | Value |
| :--- | :--- |
| `schemaVersion` | `2` |
| `id` | `lapis-meta-steam` |
| `version` | `0.5.0-beta.1`, kept equal to `Cargo.toml` by `tests/manifest.rs` |
| `kind` | [`MetadataProvider`](#metadataprovider) |
| `displayName` | `Steam metadata` |
| `provides` | [`metadata:steam`](#metadatasteam) |
| `permissions` | [`network`](#network) |
| `platforms` | `windows` or `linux` |
| `entryPoints` | [`bin/lapis-meta-steam`](#binlapis-meta-steam) |

`files` is not in the templates: `lapis-extpack` adds it (every file's size and BLAKE3 hash)
when it packs; schema v2 has no `publisherKey` or `signature` (see
[lapis-extension.schema.json][schema] and [lapis-extension-package.md][package]). The manifest has no member for settings; the two
settings, [`webApiKey`](#webapikey) and [`saveHints`](#savehints), are described by
[config.schema.json](../../../extensions/lapis-meta-steam/config.schema.json).

### `MetadataProvider`

**Since** 0.1.0

**Params** n/a

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `"kind": "MetadataProvider"`

**Notes** The manifest `kind`. The host runs the entry point for metadata operations
(`describe`, `search`, `discover`, `version`) of the capabilities it provides.

### `metadata:steam`

**Since** 0.1.0

**Params** n/a

**Result** n/a

**Errors** A request whose `capability` is anything else is refused with `-32602`
`steam.bad-request` ([errors](errors.md#-32602)).

**Events** n/a

**Example** `"provides": ["metadata:steam"]`

**Notes** The only capability. It serves games whose canonical id is in the `steam` namespace,
`steam:<app id>`.

### `network`

**Since** 0.1.0

**Params** n/a

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `"permissions": ["network"]`

**Notes** The program talks to Steam's store and Web API, downloads images from Steam's image
hosts, and asks api.steamcmd.net (a third-party mirror of Steam's app info) for save path hints
unless [`saveHints`](#savehints) is false (crate README,
[Endpoints](../../../extensions/lapis-meta-steam/README.md#endpoints)).
Permissions tell the player what to expect; they are not a sandbox.

### `bin/lapis-meta-steam`

**Since** 0.1.0

**Params** No command-line arguments; the request comes on stdin.

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `"entryPoints": ["bin/lapis-meta-steam.exe"]` (Windows),
`"entryPoints": ["bin/lapis-meta-steam"]` (Linux)

**Notes** `entryPoints[0]`, the program the host starts, built from
`extensions/lapis-meta-steam/src/main.rs` and staged by `just stage lapis-meta-steam <platform>`.

### `webApiKey`

**Since** 0.1.0

**Params** A string of 32 hex digits (schema pattern `^([0-9A-Fa-f]{32})?$`, `writeOnly`,
`format: password`). An empty string, whitespace only or `null` means no key.

**Result** n/a

**Errors** An unusable value is ignored with a warning on stderr (the value is never printed);
`describe` then runs keyless. Without a usable key, a game whose achievements cannot be read
fails with [`steam.achievements-unavailable`](errors.md#steamachievements-unavailable) and the
action "Add a Steam Web API key ...".

**Events** n/a

**Example** `<dataDir>/config.json`: `{ "webApiKey": "<32 hex digits>" }`

**Notes** A property of [config.schema.json](../../../extensions/lapis-meta-steam/config.schema.json),
beside [`saveHints`](#savehints). Read only by `describe`, from `config.json` in the extension's data folder
(`<lapis data root>/extension-data/lapis-meta-steam/`); never from the environment. With a key,
achievements are read from Steam's keyed schema first, then filled in from the keyless endpoint.
A launcher that offers the key should set `webApiKey` in the existing object and keep the other
members (crate README, [Optional Web API key](../../../extensions/lapis-meta-steam/README.md#optional-web-api-key)).

### `saveHints`

**Since** 0.4.0

**Params** A boolean, default `true`; `null` or absent means `true`.

**Result** n/a

**Errors** A value that is not a boolean is taken as `true`, with a warning on stderr (the value
is never printed). A failure of the source it switches never fails `describe`; only `savePaths`
is left out.

**Events** n/a

**Example** `<dataDir>/config.json`: `{ "saveHints": false }`

**Notes** Read only by `describe`, from the same `config.json` as `webApiKey` and judged
independently of it. When true, `describe` asks api.steamcmd.net for the game's Steam Cloud
(UFS) rules and sends them as `savePaths` ([methods.md](methods.md#describe); crate README,
[Save path hints](../../../extensions/lapis-meta-steam/README.md#save-path-hints)). When false,
nothing is asked and no `savePaths` is sent.

[schema]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.6/protocol/v1/lapis-extension.schema.json
[package]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.6/protocol/v1/lapis-extension-package.md
