# `lapis-remote-store` manifest

Two manifest templates, [lapis-extension.windows.json](../../../extensions/lapis-remote-store/lapis-extension.windows.json)
and [lapis-extension.linux.json](../../../extensions/lapis-remote-store/lapis-extension.linux.json),
identical except for `platforms` and the `.exe` of the entry point (`tests/manifest.rs` keeps
them exact, checks them with lapis-domain `v0.1.0-beta.11` and keeps `version` equal to
`Cargo.toml`):

| Field | Value |
| :--- | :--- |
| `schemaVersion` | `2` |
| `id` | `lapis-remote-store` |
| `version` | `0.1.0-beta.2` |
| `kind` | [`Remote`](#remote) |
| `displayName` | `Cloud remote store` |
| `provides` | [`remote:store`](#remotestore) |
| `permissions` | [`network`](#network) |
| `platforms` | `windows` or `linux` |
| `entryPoints` | [`bin/lapis-remote-store`](#binlapis-remote-store) |
| `remote` | see [The remote section](#the-remote-section) |

`files` is not in the templates: `lapis-extpack` adds it (every file's size and BLAKE3 hash)
when it packs; schema v2 has no `publisherKey` or `signature` (see
[lapis-extension.schema.json][schema] and [lapis-extension-package.md][package]). There is no
`configSchema` (no extension-level settings): everything is per instance.

### `Remote`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `"kind": "Remote"`

**Notes** The manifest `kind`: a long-lived sidecar started once for all instances ([methods](methods.md)). Needs core `v0.1.0-beta.9` or later (`lapis-extpack` of beta.8 refuses it).

### `remote:store`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `"provides": ["remote:store"]`

**Notes** The only capability: a cloud or folder remote for Lapis sync. Matches `^remote:[a-z0-9._-]{1,64}$`.

### `network`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `"permissions": ["network"]`

**Notes** Needed to reach S3, Google Drive, OneDrive, Dropbox and WebDAV, and for the OAuth token exchange. The OAuth redirect listens on 127.0.0.1 only.

### `bin/lapis-remote-store`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `"entryPoints": ["bin/lapis-remote-store.exe"]` (Windows), `["bin/lapis-remote-store"]` (Linux)

**Notes** The sidecar binary (`src/main.rs`), built by `just stage lapis-remote-store <platform>`. Run by hand it reads JSON lines on stdin, see [development.md](../development.md).

### `LAPIS_EXTENSION_KIND`

**Since** 0.1.0-beta.1

**Params** An environment variable, read by `src/main.rs`.

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `LAPIS_EXTENSION_KIND=Remote`

**Notes** Set by the host for every long-lived Remote sidecar. Read once at start: any other value (or none) is reported on stderr and the Remote protocol is served anyway. No other environment variable is read (no `AWS_*`, no `~/.aws` files).

## The remote section

- `protocol`: `1`, the Remote protocol of [lapis-sync.md section 6][sync].
- `maxBlobBytes`: `268435456` (256 MiB), equal to the library's blob limit.
- `datasets`: absent, so every dataset (library, playtime, achievements, history,
  configProfiles, saves).
- `maxInstances`: absent, so no limit; one process serves all instances.
- `instanceSchema`: one flat form for every storage (core's open question 2: no per-backend
  schemas yet), described below. `configure` validates the members of the chosen `backend`
  and ignores those of other backends.

## Instance config

The members of `remote.instanceSchema` (all strings except `virtualHostStyle`). `format: "secret"`
members are kept by the engine in the OS keychain and reach the sidecar only in
`configure.secrets`; they are never written by the sidecar. Examples, one per storage (secrets
are set separately):

```json
{"backend":"s3","bucket":"my-lapis","region":"eu-central-1","accessKeyId":"AKIAEXAMPLE"}
{"backend":"s3","bucket":"lapis","region":"auto","endpoint":"https://ACCOUNT_ID.r2.cloudflarestorage.com","accessKeyId":"r2-key-id"}
{"backend":"s3","bucket":"lapis","region":"us-east-1","endpoint":"http://127.0.0.1:9000","accessKeyId":"minio-user"}
{"backend":"gdrive"}
{"backend":"onedrive"}
{"backend":"dropbox","clientId":"YOUR_APP_KEY"}
{"backend":"webdav","endpoint":"https://cloud.example.com/remote.php/dav/files/me","username":"me","root":"/Lapis"}
{"backend":"fs","root":"/mnt/nas/lapis","encryption":"none"}
```

### `backend`

**Since** 0.1.0-beta.1

**Params** `string`, required: `s3`, `gdrive`, `onedrive`, `dropbox`, `webdav` or `fs`.

**Result** n/a

**Errors** [`remote.invalid-config`](errors.md#remoteinvalid-config) with `/backend` in `data.paths` when invalid.

**Events** n/a

**Example** `"backend": "s3"`

**Notes** Which storage. `fs` is a local or network folder (for example a NAS share). The library's `memory` backend is for tests and refused here.

### `encryption`

**Since** 0.1.0-beta.1

**Params** `string`: `xchacha20poly1305-argon2id` (default) or `none`.

**Result** n/a

**Errors** [`remote.invalid-config`](errors.md#remoteinvalid-config) with `/encryption` in `data.paths` when invalid.

**Events** n/a

**Example** `"encryption": "none"`

**Notes** Client-side encryption with a passphrase (Argon2id, XChaCha20-Poly1305), set up by `unlock` with `create: true`. `none` stores plaintext and is set up by the first `status`. Must match what the remote was created with (else `remote.format-mismatch`).

### `root`

**Since** 0.1.0-beta.1

**Params** `string`, optional; required for `fs`.

**Result** n/a

**Errors** [`remote.invalid-config`](errors.md#remoteinvalid-config) with `/root` in `data.paths` when invalid.

**Events** n/a

**Example** `"root": "/Lapis"`

**Notes** Folder in the storage. Defaults: `/` (S3, Dropbox, WebDAV), `/Lapis` (Google Drive), `/Apps/Lapis` (OneDrive). Must not contain `..`. Blank counts as unset.

### `bucket`

**Since** 0.1.0-beta.1

**Params** `string`, required for `s3`.

**Result** n/a

**Errors** [`remote.invalid-config`](errors.md#remoteinvalid-config) with `/bucket` in `data.paths` when invalid.

**Events** n/a

**Example** `"bucket": "my-lapis"`

**Notes** S3 only.

### `region`

**Since** 0.1.0-beta.1

**Params** `string`, required for `s3`.

**Result** n/a

**Errors** [`remote.invalid-config`](errors.md#remoteinvalid-config) with `/region` in `data.paths` when invalid.

**Events** n/a

**Example** `"region": "auto"`

**Notes** S3 only; `auto` for Cloudflare R2, `us-east-1` for MinIO.

### `endpoint`

**Since** 0.1.0-beta.1

**Params** `string`: optional for `s3`, required for `webdav`.

**Result** n/a

**Errors** [`remote.invalid-config`](errors.md#remoteinvalid-config) with `/endpoint` in `data.paths` when invalid.

**Events** n/a

**Example** `"endpoint": "https://dav.example.com/dav"`

**Notes** An http(s) URL. WebDAV needs https, plain http only for `localhost`, `127.0.0.1` and `[::1]`.

### `virtualHostStyle`

**Since** 0.1.0-beta.1

**Params** `boolean`, default `false`.

**Result** n/a

**Errors** [`remote.invalid-config`](errors.md#remoteinvalid-config) with `/virtualHostStyle` in `data.paths` when invalid.

**Events** n/a

**Example** `"virtualHostStyle": true`

**Notes** S3 only: virtual-host style addressing instead of path style.

### `accessKeyId`

**Since** 0.1.0-beta.1

**Params** `string`, required for `s3`.

**Result** n/a

**Errors** [`remote.invalid-config`](errors.md#remoteinvalid-config) with `/accessKeyId` in `data.paths` when invalid.

**Events** n/a

**Example** `"accessKeyId": "AKIAEXAMPLE"`

**Notes** S3 only. Its secret is [`secretAccessKey`](#secretaccesskey).

### `secretAccessKey`

**Since** 0.1.0-beta.1

**Params** `string`, `format: "secret"`.

**Result** n/a

**Errors** n/a; a missing value is reported by `status`.

**Events** n/a

**Example** `"secrets": {"/secretAccessKey": "…"}` in `configure`

**Notes** S3 only. Without it the config is still accepted and `status` is `authRequired` / `remote.auth-required` / `editConfig`.

### `username`

**Since** 0.1.0-beta.1

**Params** `string`, required for `webdav`.

**Result** n/a

**Errors** [`remote.invalid-config`](errors.md#remoteinvalid-config) with `/username` in `data.paths` when invalid.

**Events** n/a

**Example** `"username": "me"`

**Notes** WebDAV only. Its secret is [`password`](#password).

### `password`

**Since** 0.1.0-beta.1

**Params** `string`, `format: "secret"`.

**Result** n/a

**Errors** n/a; a missing value is reported by `status`.

**Events** n/a

**Example** `"secrets": {"/password": "…"}` in `configure`

**Notes** WebDAV only. Without it `status` is `authRequired` / `remote.auth-required` / `editConfig`.

### `clientId`

**Since** 0.1.0-beta.1

**Params** `string`, at most 256 bytes, no whitespace.

**Result** n/a

**Errors** [`remote.invalid-config`](errors.md#remoteinvalid-config) with `/clientId` in `data.paths` when invalid.

**Events** n/a

**Example** `"clientId": "YOUR_CLIENT_ID.apps.googleusercontent.com"`

**Notes** Google Drive, OneDrive, Dropbox: an advanced override of the host's OAuth client (`oauthClients`); leave it empty normally. Blank counts as unset. See [README.md](README.md#oauth-setup).

### `clientSecret`

**Since** 0.1.0-beta.1

**Params** `string`, `format: "secret"`, at most 512 bytes.

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `"secrets": {"/clientSecret": "…"}` in `configure`

**Notes** Only with your own [`clientId`](#clientid); never combined with the host's client. Google Drive and Dropbox need one (OpenDAL 0.57 refreshes with it).

[schema]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.11/protocol/v1/lapis-extension.schema.json
[package]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.11/protocol/v1/lapis-extension-package.md
[sync]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.11/protocol/v1/lapis-sync.md#6-remote-sidecar-protocol-p4-core-06
