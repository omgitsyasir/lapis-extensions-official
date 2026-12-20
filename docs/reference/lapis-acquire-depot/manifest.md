# `lapis-acquire-depot` manifest and settings

Two manifest templates, [lapis-extension.windows.json](../../../extensions/lapis-acquire-depot/lapis-extension.windows.json)
and [lapis-extension.linux.json](../../../extensions/lapis-acquire-depot/lapis-extension.linux.json),
identical except for `platforms` and the `.exe` of the entry point. The extension is distributed
under GPL-2.0-only because it links `steam-depot-downloader-mod`.

### `Acquisition`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `"kind": "Acquisition"`

**Notes** The extension kind. A sidecar is started once per `acquire` request.

### `acquisition:depot`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `"provides": ["acquisition:depot"]`

**Notes** Serves driver key `depot` and `depot.<variant>`.

### `network`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `"permissions": ["network"]`

**Notes** Manifest endpoints, Steam PICS, the CDN and optional fallbacks are reached over HTTPS.

### `bin/lapis-acquire-depot`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `"entryPoints": ["bin/lapis-acquire-depot.exe"]`

**Notes** The sidecar binary (no `.exe` on Linux).

### `manifest_url_templates`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `["https://your-mirror.example/manifests/{appId}.zip"]`

**Notes** Ordered array of strings; `{appId}` (or `{appid}`) is replaced with the Steam App ID. Tried in order until a ZIP bundle with at least one `*.manifest` is returned. **No sources ship with the extension**: the default is empty, and with no source and no archive it fails with `depot.no-sources`.

### `use_steamtools_fallback`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `false`

**Notes** Boolean, default `false`. When on, a bundle missing depot keys for listed depots asks steamtools.games for keys and app tokens.

### `branch`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `"public"`

**Notes** Enum: `public`, `beta`, `beta_1`, `ptb`, `experimental`, `staging`. Default `public`. Overridden per job by `selection.branch`.

### `branch_password`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `"format": "secret"`

**Notes** Optional secret from `LAPIS_EXTENSION_SECRETS` (`/branch_password`). Reserved for private branches; not logged.

### `os`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `"windows"`

**Notes** Enum: `windows`, `linux`, `macos`, `all`; default `windows`. Filters PICS depots by `oslist` and selects launch entries. Overridden by `selection.os`.

### `osarch`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `"64"`

**Notes** Enum: `64`, `32`, `all`; default `64`. Filters PICS depots by `osarch`. Overridden by `selection.osarch`.

### `language`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `"english"`

**Notes** Default `english`. Filters language depots unless `all_languages` is on. Overridden by `selection.language`.

### `all_languages`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `false`

**Notes** Boolean, default `false`: keep every language depot instead of filtering by `language`.

### `include_dlc`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `true`

**Notes** Boolean, default `true`. Off drops depots with a `dlcappid`. Overridden by `selection.includeDlc` and `selection.dlcIds`.

### `concurrency`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `16`

**Notes** Integer 1 to 64, default `16`; passed to the downloader as `max_downloads`.

### `custom_auth_header`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `"format": "secret"`

**Notes** Optional secret (`/custom_auth_header`); sent as the `Authorization` header to your manifest endpoints. Never logged.

### `hubcap_api_key`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `"format": "secret"`

**Notes** Optional secret (`/hubcap_api_key`). When set, a last-resort GET of `https://hubcapmanifest.com/api/v1/manifest/{appId}` with `Authorization: Bearer <key>` is tried after your endpoints fail.

### `cdn_servers`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `"cache.lan:8080, https://cdn.example"`

**Notes** Comma-separated `host[:port]` content servers (e.g. a Lancache); `https://` forces TLS. Empty uses Steam's content server directory.

### `archive_enabled`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `true`

**Notes** Boolean, default `true`. Saves pulled bundles under the local archive and reuses them while they match PICS manifest ids.

### `archive_dir`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `""`

**Notes** Optional folder for the local archive; empty uses `<dataDir>/archive`.
