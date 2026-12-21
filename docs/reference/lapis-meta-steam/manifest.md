# `lapis-meta-steam` manifest and settings

Two manifest templates, [lapis-extension.windows.json](../../../extensions/lapis-meta-steam/lapis-extension.windows.json)
and [lapis-extension.linux.json](../../../extensions/lapis-meta-steam/lapis-extension.linux.json),
identical except for `platforms` and the `.exe` of the entry point:

| Field | Value |
| :--- | :--- |
| `schemaVersion` | `2` |
| `id` | `lapis-meta-steam` |
| `version` | `0.8.0-beta.3`, kept equal to `Cargo.toml` by `tests/manifest.rs` |
| `kind` | [`MetadataProvider`](#metadataprovider) |
| `displayName` | `Steam metadata` |
| `provides` | [`metadata:steam`](#metadatasteam) |
| `permissions` | [`network`](#network) |
| `platforms` | `windows` or `linux` |
| `entryPoints` | [`bin/lapis-meta-steam`](#binlapis-meta-steam) |
| `configSchema` | the two settings, [`webApiKey`](#webapikey) and [`saveHints`](#savehints) (since 0.5.0-beta.2; see [below](#the-configschema-member)) |

`files` is not in the templates: `lapis-extpack` adds it (every file's size and BLAKE3 hash)
when it packs; schema v2 has no `publisherKey` or `signature` (see
[lapis-extension.schema.json][schema] and [lapis-extension-package.md][package]).

### The `configSchema` member

Since 0.5.0-beta.2 both templates carry the same `configSchema` (lapis-core v0.1.0-beta.7
and later accept it and check it on install; `tests/manifest.rs` checks it with core's own
`check_config_schema`):

```json
"configSchema": {
  "type": "object",
  "properties": {
    "webApiKey": { "type": "string", "format": "secret", "pattern": "^([0-9A-Fa-f]{32})?$",
                   "title": "Steam Web API key", "description": "Optional. ..." },
    "saveHints": { "type": "boolean", "title": "Save location hints",
                   "description": "... On by default." }
  }
}
```

Nothing is `required` and no property has a `default`: `saveHints` defaults to `true` in the
program, applied last, so a legacy `config.json` that turned it off keeps working (the engine
fills only declared defaults into its file). A host renders the schema as a form and stores the
value with `set_extension_config`; how each setting then reaches the program is in
[README, Config](README.md#config). It replaces the separate JSON schema file of earlier
versions.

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

**Notes** The program talks to Steam's store and Web API, reads Steam's PICS app info directly
from Steam's Connection Manager over an anonymous logon, and downloads images from Steam's
image hosts. Save path hints come from that app info unless [`saveHints`](#savehints) is false;
the library logo path is read from it either way (crate README,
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

**Since** 0.1.0 (host config and `LAPIS_EXTENSION_SECRETS` since 0.5.0-beta.2)

**Params** A string of 32 hex digits; in `configSchema` a `format: "secret"` string with pattern
`^([0-9A-Fa-f]{32})?$`. Leading and trailing whitespace is trimmed. An empty string, whitespace
only, `null` or absent means no key from that source.

**Result** n/a

**Errors** A value that is not 32 hex digits (or not a string) is ignored with a warning on
stderr that names the source but never the value, and the next source is asked. Without a
usable key `describe` runs keyless; a game whose achievements cannot be read then fails with
[`steam.achievements-unavailable`](errors.md#steamachievements-unavailable) and the action
"Add a Steam Web API key (webApiKey) in this extension's settings.".

**Events** n/a

**Example** Host config, which core keeps in the OS keychain:
`set_extension_config("lapis-meta-steam", {"webApiKey": "<32 hex digits>"})`; the sidecar then
gets `LAPIS_EXTENSION_SECRETS={"/webApiKey":"<32 hex digits>"}`. Legacy:
`<dataDir>/config.json` holding `{ "webApiKey": "<32 hex digits>" }`.

**Notes** Read only by `describe`. Sources, first usable wins:
[`LAPIS_EXTENSION_SECRETS`](README.md#lapis_extension_secrets) member `"/webApiKey"` (a bare
`"webApiKey"` member there is not read), then the legacy `<dataDir>/config.json` member
`webApiKey`, then none. The engine's config file never holds it (core strips secrets) and a
`webApiKey` found there is ignored. The program never reads the keychain itself. With a key,
achievements are read from Steam's keyed schema first, then filled in from the keyless endpoint.
Migrating a legacy key: [README, Migration notes for hosts](README.md#migration-notes-for-hosts).

### `saveHints`

**Since** 0.4.0 (host config since 0.5.0-beta.2)

**Params** A boolean; no `default` in `configSchema`. `null` or absent means "not set here".

**Result** n/a

**Errors** A value that is not a boolean is ignored with a warning on stderr (the value is never
printed), and the next source is asked. A failure of the source it switches never fails
`describe`; only `savePaths` and `configPathHints` are left out.

**Events** n/a

**Example** Host config: `set_extension_config("lapis-meta-steam", {"saveHints": false})`; the
engine file `<dataDir>/.lapis/extension-config.json` then holds `{"saveHints": false}`. Legacy:
`<dataDir>/config.json` holding `{ "saveHints": false }`.

**Notes** Read only by `describe`. Sources, first usable wins: the engine file named by
[`LAPIS_EXTENSION_CONFIG`](README.md#lapis_extension_config), then the legacy
`<dataDir>/config.json`, then `true`. Each source is judged independently of `webApiKey`. When
true, `describe` sends the game's Steam Cloud (UFS) rules from Steam's PICS app info as
`savePaths`, and the config files among them as `configPathHints` (since 0.6.0-beta.1)
([methods.md](methods.md#describe); crate README,
[Save path hints](../../../extensions/lapis-meta-steam/README.md#save-path-hints),
[Config path hints](../../../extensions/lapis-meta-steam/README.md#config-path-hints)), and
keeps that trimmed app info in the cache for 7 days. When false, neither `savePaths` nor
`configPathHints` is sent and nothing is cached; the app info is still read once for the
library logo path.

[schema]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.11/protocol/v1/lapis-extension.schema.json
[package]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.11/protocol/v1/lapis-extension-package.md
