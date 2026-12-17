# `lapis-remote-store`

A cloud remote store for Lapis sync: op batches and content-addressed blobs on S3 (and
S3-compatible stores), Google Drive, OneDrive, Dropbox, WebDAV or a local folder, through
Apache OpenDAL 0.57, with client-side encryption on by default.

## Status

0.1.0-beta.2: a `Remote` extension (manifest kind `Remote`, provides `remote:store`) for
lapis-core `v0.1.0-beta.10`. The binary `lapis-remote-store` is one long-lived sidecar for every
instance (`remoteId`) of the extension; it speaks the Remote protocol v1 of
[lapis-sync.md section 6][sync] over JSON-RPC lines on stdin/stdout.

- Methods and notifications: [methods.md](methods.md).
- Error codes (`store.*` of the library, `remote.*` of the wire, and how they map):
  [errors.md](errors.md).
- Manifest, the `remote` section and the per-instance config: [manifest.md](manifest.md).

## The sidecar

- The host starts it once with `LAPIS_EXTENSION_KIND=Remote`, sends `initialize` (device id and
  host params), then `configure` for each instance. Every other call names its `remoteId`.
- Up to 8 requests run at once and are answered in completion order; `$/cancel` gives one up
  (it is never answered, and a cancelled `getBlob` never writes its destination). `shutdown` or
  the end of stdin stops the process; host params changes arrive as `hostParamsChanged`.
- Secrets are split. The engine keeps the user's secrets of the instance config
  (`/secretAccessKey`, `/password`, `/clientSecret`) in its own keychain and sends them in
  `configure.secrets`; the sidecar holds them in memory only. The sidecar keeps what it makes
  itself in the OS keychain ([Secrets](#secrets)): the derived key, the refresh token and the
  client id the token belongs to.
- `status` answers `{state, code?, action?, message?}`; the action tells the host what the user
  can do (`authorize`, `unlock`, `create`, `editConfig`). The table is in
  [methods.md](methods.md#status).

### Wire limits

| Limit | Value |
| :--- | :--- |
| Op JSON per `pushOps` | 6 MiB |
| Op JSON per `pullOps` page | 6 MiB (the first batch of a page always fits) |
| Ops per `pullOps` page | `limit`, default 2000 |
| Stored batch `pullOps` will send | 7 MiB (larger ones are skipped with a `log` line) |
| Hashes per `hasBlobs` | 1000 (16 checked at once) |
| Blob size (`maxBlobBytes`) | 256 MiB |
| Incoming line | 64 MiB |
| Outgoing line | 8 MiB |
| `authorize` waits for the browser | 10 minutes |

## Library API

| `Store` method | Remote method | What it does |
| :--- | :--- | :--- |
| `init(passphrase, kdf)` | `unlock` with `create: true` | Creates `format.json` (or joins an existing remote) and keeps the derived key. |
| `unlock(passphrase)` | `unlock` | Checks the passphrase against the remote's verifier and keeps the derived key. |
| `lock()` | `lock` | Deletes the stored key. |
| `push_ops(device, batchId, bytes)` | `pushOps` | Appends one op batch; returns its seq. Idempotent per `batchId`. |
| `pull_ops(cursor)` | n/a | Batches after an opaque cursor, at most 256 per call, plus `more`. |
| `pull_ops_page(cursor, accept)` | `pullOps` | The same, stopping before the first batch `accept` refuses (not consumed, `more` true). |
| `has_blobs(hashes)` | `hasBlobs` | The subset of BLAKE3 hashes already on the remote. |
| `put_blob(hash, path)` | `putBlob` | Uploads a local file whose BLAKE3 must equal `hash`. |
| `get_blob(hash, dest)` | n/a | Downloads, verifies and atomically writes a blob to an absolute path. |
| `get_blob_cancellable(hash, dest, flag)` | `getBlob` | The same; a set flag before the rename leaves no file. |
| `status()` | `status` | `ok`, `offline`, `authRequired`, `locked` or `error` (with `code` and `message`). |

`Store::from_config(config, secrets)` builds the backend from a `RemoteConfig` (the wire builds
it from the [instance config](manifest.md#instance-config)) and
the [secrets](#secrets); `Store::from_config_with_clients(config, secrets, clients)` also takes
the host's OAuth clients ([OAuth setup](#oauth-setup)). The `oauth` module has the [authorization flow](#oauth-setup) helpers.

## Bucket layout

Everything sits under `lapis/v1/` below the backend root:

| Key | Content |
| :--- | :--- |
| `lapis/v1/format.json` | Plaintext format marker (below). |
| `lapis/v1/devices/<deviceId>.json[.enc]` | `{"deviceId","name","lastPushAtMs","headSeq"}`; `lastPushAtMs` is Unix milliseconds. |
| `lapis/v1/ops/<deviceId>/<seq:020>-<batchId>.json[.enc]` | One op batch, immutable. `seq` is zero-padded to 20 digits and starts at 1. |
| `lapis/v1/blobs/<xx>/<name>` | One blob. `name` is the BLAKE3 hex in plaintext mode, its HMAC when encrypted; `xx` is its first two characters. |

`.enc` marks encrypted objects. Device, batch and remote ids are 1 to 64 of `[A-Za-z0-9_-]`.

The format marker, encrypted and plaintext:

```json
{"v":1,"encryption":"xchacha20poly1305-argon2id","kdf":{"salt":"<base64, 16 bytes>","m":65536,"t":3,"p":1},"verifier":"<base64>"}
```

```json
{"v":1,"encryption":"none"}
```

Rules:

- Pushing a `batchId` that already exists for the device returns its seq and writes nothing.
  Otherwise the seq is the highest one plus 1, written with "if not exists" where the backend
  supports it (memory, fs, S3).
- The device record is written before the first op of a new device and updated after every
  op, so `pull_ops` finds every device by listing `devices/`.
- Concurrent `init` from two devices: with "if not exists" (memory, fs, S3) exactly one
  `format.json` wins and the other device joins it (a different passphrase is
  `store.format-mismatch`). Drive, OneDrive, Dropbox and WebDAV have no conditional create:
  the device writes, re-reads and joins another device's format if it finds one, but two
  writes that land between each other's write and re-read can both succeed, and the later one
  wins; the other device then reports `store.locked` and must unlock with the winner's
  passphrase. Run the first `init` from one device.
- `pull_ops` lists `ops/<deviceId>/`, using `start_after` where the backend supports it (S3
  only in OpenDAL 0.57) and always filtering by seq. Batches come ordered by device id, then
  seq. The cursor is base64url of `{"v":1,"heads":{"<deviceId>":<lastSeq>}}`; treat it as
  opaque.
- A missing `format.json` is `store.not-initialized` for everything but `init` and `status`.

## Crypto

- Argon2id (m 64 MiB, t 3, p 1, a random 16-byte salt) turns the passphrase into a 32-byte
  master key. KDF parameters read from a bucket must be within m 8 to 1048576 KiB, t 1 to 16,
  p 1 to 16, else `store.format-mismatch`.
- HKDF-SHA256 derives two subkeys with the infos `lapis-remote-store/v1/enc` and
  `lapis-remote-store/v1/name`.
- Every object is `LRS1 || nonce (24 bytes) || XChaCha20-Poly1305 ciphertext and tag`, with the
  object key as associated data, so moving an object to another key fails authentication.
- `format.json` holds a verifier: a fixed plaintext sealed under the key. A wrong passphrase
  fails to open it (`store.wrong-passphrase`).
- Blob names are HMAC-SHA256 (name subkey) of the BLAKE3 hex.

The bucket sees object sizes and counts, device and batch ids, and timing. It does not see
content, device names or plaintext content hashes. The passphrase is never stored; the master
key is kept in the OS keychain while unlocked. Plaintext mode (`"encryption": "none"`) must be
chosen explicitly, and a remote whose `format.json` disagrees with the local config fails with
`store.format-mismatch`.

## Secrets

Kept by the `SecretStore` trait, in production the OS keychain: service `lapis-remote-store`,
account `<remoteId>/<name>`.

| Name | Used by |
| :--- | :--- |
| `key` | The derived master key (base64), while unlocked. |
| `refresh-token` | Google Drive, OneDrive, Dropbox. |
| `oauth-client-id` | Google Drive, OneDrive, Dropbox: the client id the refresh token was issued to (not secret). |
| `client-secret` | Only with the user's `clientId` override (optional): that client's secret. The host's secret is never stored. |
| `s3-secret-key` | S3. |
| `webdav-password` | WebDAV. |

Windows uses the Credential Manager, macOS the Keychain, Linux the Secret Service over D-Bus
(a running GNOME Keyring or KWallet is needed). Secrets are never in the config or in logs; an
unreachable keychain is `store.secret-store-unavailable`. `forget` deletes every name of the
remote.

Through the wire, `client-secret`, `s3-secret-key` and `webdav-password` are never written: the
engine holds them and sends them in `configure.secrets` (`/clientSecret`, `/secretAccessKey`,
`/password`). Without the S3 secret key or WebDAV password `status` is `authRequired` with
action `editConfig`.

## OAuth setup

Users do not register an app. The flow is the authorization code grant with PKCE (S256) and a
random `state`, redirected to a loopback listener on 127.0.0.1 (`localhost` for OneDrive). Only
the refresh token is kept; OpenDAL refreshes access tokens itself.

### Where the OAuth client comes from

- The host supplies one OAuth client per provider, as a map keyed by provider id (`gdrive`,
  `onedrive`, `dropbox`) that lists only the providers the host has ids for. On the wire it is
  `hostParams.oauthClients` of `initialize` and `hostParamsChanged`, or a top-level
  `oauthClients` in the `configure`/`authorize` params, which wins (the engine merges the host
  params in). A malformed map reads as absent. Unknown provider keys and unknown fields are
  ignored; only the entry for the remote's provider is validated. In the library it is `HostOauthClients`,
  passed to `Store::from_config_with_clients(config, secrets, clients)`:

  ```
  {"gdrive":{"clientId":"<id>","clientSecret":"<secret>"},"dropbox":{"clientId":"<id>"}}
  ```
- The Lapis launcher ships Lapis's registered client ids; other hosts bring their own. Nothing
  is compiled into the extension.
- Advanced override: the instance config's `clientId` (with `/clientSecret`, if the client has
  one) wins over the host when set. A blank `clientId` counts as unset. The host's secret is
  never combined with the user's id, or the other way round.
- Neither: `store.oauth-client-missing` (on the wire `remote.oauth-client-missing`, status
  action `editConfig`).
- Installed-app client secrets are not confidential. The host's secret is never written to the
  keychain.
- The refresh token is bound to the client it was issued to: `oauth-client-id` is stored next
  to it, and building the backend with a different client later is `store.auth-required`
  (authorize again). Remotes authorized before this was stored are accepted.

### Google Drive

- Scope `https://www.googleapis.com/auth/drive.file` only: non-sensitive, so no restricted-scope
  review. The app sees only files it created.
- Data lives in a visible `Lapis` folder at the root of My Drive (default root `/Lapis`).
- OpenDAL 0.57 uses only `files.list` (children of a folder id, with `root` as the parent
  alias), `files.get`, `files.create` (folders and multipart uploads), `files.update` (media,
  trashing) and `files.copy`, and refreshes with the refresh token, client id and client secret
  (no scope). All of these work under `drive.file` for items the app created.
- Caveats: files created under one Google Cloud project's client are invisible to another
  project's client, so switching between the host client and an override shows an empty
  remote and creates a second `Lapis` folder. Do not create the `Lapis` folder or upload into it
  by hand: a folder the user made is invisible, and OpenDAL creates a second one.

### For host developers and the advanced override

The registration steps for a host's own client, or for a user's `clientId` override.
Google Drive and Dropbox need a client secret (OpenDAL 0.57 refreshes with it); for OneDrive it
is optional.

Google Drive:

1. In the Google Cloud Console, create a project and enable the Google Drive API.
2. Configure the OAuth consent screen: External, add the scope
   `https://www.googleapis.com/auth/drive.file` (add test users while in "Testing").
3. Credentials, Create OAuth client ID, application type Desktop app. Copy the client id and
   the client secret: OpenDAL 0.57 needs both.
4. Nothing is registered for the redirect: Lapis sends `http://127.0.0.1:<port>/callback`
   with a free port, which Desktop app clients accept.
5. Refresh tokens of apps in "Testing" expire after 7 days unless the app is published.

OneDrive:

1. In Microsoft Entra, register an app; supported account types including personal accounts.
2. Platform "Mobile and desktop applications", redirect URI exactly `http://localhost/callback`;
   allow public client flows. Lapis sends `http://localhost:<port>/callback` with a free port:
   Microsoft ignores the port for `localhost` but matches the path, so `http://localhost` alone
   fails with AADSTS50011.
3. API permissions `Files.ReadWrite` and `offline_access`. A client secret is optional.
4. The default root is `/Apps/Lapis`. The `Files.ReadWrite.AppFolder` permission is not used
   because OpenDAL 0.57 addresses paths under the drive root, which AppFolder cannot reach.

Dropbox:

1. In the App Console, create an app with Scoped access and an App folder.
2. Permissions `files.content.read`, `files.content.write` and `files.metadata.read`.
3. Redirect URI exactly `http://127.0.0.1:53682/callback`: Lapis sends this one (the port is
   fixed for Dropbox, so it must be free during authorization).
4. The app key is the client id; the app secret is required.

## Instance config

The per-instance config is the manifest's flat `remote.instanceSchema`, documented field by
field in [manifest.md](manifest.md#instance-config) with one example per storage. S3 never
reads `AWS_*` variables, `~/.aws` files or the EC2 metadata endpoint.

## Limits

Library defaults (the wire's tighter limits are in [Wire limits](#wire-limits)):

| Limit | Default |
| :--- | :--- |
| Blob size | 256 MiB |
| Op batch size | 16 MiB |
| Batches per `pull_ops` | 256 |
| Hashes per `has_blobs` | 1024 |

## Errors

Every library failure is a `store.*` code and every wire error a `remote.*` code: see
[errors.md](errors.md).

## Known limits

- No retry, timeout or logging layer: core's scheduler retries `store.offline`.
- `status` reports no used bytes or quota (OpenDAL 0.57 exposes none), and the sidecar never
  sends `remote.quota-exceeded`.
- The sidecar never sends `remoteChanged` or `statusChanged`: it does not watch the remote; the
  engine polls with `pullOps` and `status`.
- An unencrypted remote is set up by its first `status` (`unlock` ignores the passphrase there).
- `forget` cannot sweep keychain entries of remotes the host no longer lists (the keychain
  cannot be listed by prefix); entries of forgotten remotes are deleted by `forget` itself.
- The device record's name is the device id (the host sends no device name).
- No compaction: cursors never expire, and the wire does not offer `compact` (`-32601`).
- OpenDAL 0.57's Google Drive backend refreshes tokens with the refresh token and client secret
  in the token URL's query string (HTTPS to `oauth2.googleapis.com`). Nothing is logged locally.
- Blobs are read and written whole, not streamed or resumed. Downloads go to a uniquely named
  temp file next to the destination, then are renamed over it.
- Derived keys are wiped from memory on drop (`zeroize`); copies made inside the AEAD, HKDF and
  keychain libraries are outside its reach.

[sync]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.10/protocol/v1/lapis-sync.md#6-remote-sidecar-protocol-p4-core-06
