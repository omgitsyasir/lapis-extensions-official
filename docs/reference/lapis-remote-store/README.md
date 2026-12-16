# `lapis-remote-store`

A cloud remote store for Lapis sync: op batches and content-addressed blobs on S3 (and
S3-compatible stores), Google Drive, OneDrive, Dropbox, WebDAV or a local folder, through
Apache OpenDAL 0.57, with client-side encryption on by default.

## Status

Foundation (P5-ext-01a), library only: `extensions/lapis-remote-store` is a Rust library crate.
There is no manifest, no sidecar binary, no package and no release yet.
The library part of P5-ext-01b's host-supplied OAuth client (ROADMAP D10) is done; see
[OAuth setup](#oauth-setup).

What waits for core's Remote contract (P4-core-06), see the 2026-12-15 request from ext in the
lapis-program core requests log (`requests/core.md`), "what the Remote kind contract must
allow":

- the Remote sidecar methods (`pushOps`, `pullOps`, `hasBlobs`, `putBlob`, `getBlob`, `status`)
  and the setup calls (`configure`, `authorize`, `test`, `unlock`);
- the manifest (`schemaVersion` 2, kind `Remote`, provides `remote:store`);
- the per-instance config location;
- the JSON-RPC error envelope.

These names are planned, not surfaces yet; P5-ext-01b adds the wire layer and documents them.

## Library API

| `Store` method | Future Remote method | What it does |
| :--- | :--- | :--- |
| `init(passphrase, kdf)` | `configure` | Creates `format.json` (or joins an existing remote) and keeps the derived key. |
| `unlock(passphrase)` | `unlock` | Checks the passphrase against the remote's verifier and keeps the derived key. |
| `lock()` | n/a | Deletes the stored key. |
| `push_ops(device, batchId, bytes)` | `pushOps` | Appends one op batch; returns its seq. Idempotent per `batchId`. |
| `pull_ops(cursor)` | `pullOps` | Batches after an opaque cursor, at most 256 per call, plus `more`. |
| `has_blobs(hashes)` | `hasBlobs` | The subset of BLAKE3 hashes already on the remote. |
| `put_blob(hash, path)` | `putBlob` | Uploads a local file whose BLAKE3 must equal `hash`. |
| `get_blob(hash, dest)` | `getBlob` | Downloads, verifies and atomically writes a blob to an absolute path. |
| `status()` | `status` | `ok`, `offline`, `authRequired`, `locked` or `error` (with `code` and `message`). |

`Store::from_config(config, secrets)` builds the backend from a [config](#config-draft) and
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
- A missing `format.json` is `store.not-found` for everything but `init` and `status`.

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
| `client-secret` | Only with the user's `backend.clientId` override (optional): that client's secret. The host's secret is never stored. |
| `s3-secret-key` | S3. |
| `webdav-password` | WebDAV. |

Windows uses the Credential Manager, macOS the Keychain, Linux the Secret Service over D-Bus
(a running GNOME Keyring or KWallet is needed). Secrets are never in the config or in logs; a
missing keychain is `store.locked`.

## OAuth setup

Users do not register an app. The flow is the authorization code grant with PKCE (S256) and a
random `state`, redirected to a loopback listener on 127.0.0.1 (`localhost` for OneDrive). Only
the refresh token is kept; OpenDAL refreshes access tokens itself.

### Where the OAuth client comes from

- The host supplies one OAuth client per provider, as a map keyed by provider id (`gdrive`,
  `onedrive`, `dropbox`) that lists only the providers the host has ids for. The planned wire
  member is `oauthClients`, top-level in the `configure`/`authorize` params, added by core's
  `set_remote_host_params` and possibly re-sent (P5-ext-01b wire, after core v0.1.0-beta.9;
  planned, not a surface yet). Unknown provider keys and unknown fields are ignored; only the
  entry for the remote's provider is validated. In the library it is `HostOauthClients`,
  passed to `Store::from_config_with_clients(config, secrets, clients)`:

  ```
  {"gdrive":{"clientId":"<id>","clientSecret":"<secret>"},"dropbox":{"clientId":"<id>"}}
  ```
- The Lapis launcher ships Lapis's registered client ids; other hosts bring their own. Nothing
  is compiled into the extension.
- Advanced override: `backend.clientId` (with the `client-secret` secret, if the client has
  one) wins over the host when set. A blank `clientId` counts as unset. The host's secret is
  never combined with the user's id, or the other way round.
- Neither: `store.oauth-client-missing` (the Remote wire will report it as
  `remote.oauth-client-missing`).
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

The registration steps for a host's own client, or for a user's `backend.clientId` override.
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

## Config draft

Not yet a `config.schema.json`: the final shape and location come after P4-core-06.

| Field | Type | Notes |
| :--- | :--- | :--- |
| `remoteId` | string | 1 to 64 of `[A-Za-z0-9_-]`; names the secrets. |
| `encryption` | string | `xchacha20poly1305-argon2id` (default) or `none`. |
| `backend.type` | string | `s3`, `gdrive`, `onedrive`, `dropbox`, `webdav` or `fs` (`memory` for tests). |
| `backend.root` | string | Optional; defaults `/` (S3, Dropbox, WebDAV), `/Lapis` (Drive), `/Apps/Lapis` (OneDrive). No `..`. Required for `fs`. |
| `backend.bucket`, `backend.region`, `backend.accessKeyId` | string | S3, required. Region `auto` for Cloudflare R2, `us-east-1` for MinIO. |
| `backend.endpoint` | string | S3 (optional, http or https) and WebDAV (required; https, or http only for localhost). |
| `backend.virtualHostStyle` | bool | S3; default false (path style). |
| `backend.clientId` | string | Drive, OneDrive, Dropbox; optional advanced override of the host's OAuth client. |
| `backend.username` | string | WebDAV. |

S3 never reads `AWS_*` variables, `~/.aws` files or the EC2 metadata endpoint. Examples (secrets
are set separately):

```json
{"remoteId":"aws","backend":{"type":"s3","bucket":"my-lapis","region":"eu-central-1","accessKeyId":"AKIAEXAMPLE"}}
```

```json
{"remoteId":"minio","backend":{"type":"s3","bucket":"lapis","region":"us-east-1","endpoint":"http://127.0.0.1:9000","accessKeyId":"minio-user"}}
```

```json
{"remoteId":"r2","backend":{"type":"s3","bucket":"lapis","region":"auto","endpoint":"https://ACCOUNT_ID.r2.cloudflarestorage.com","accessKeyId":"r2-key-id"}}
```

```json
{"remoteId":"drive","backend":{"type":"gdrive"}}
```

With the advanced override (placeholder id):

```json
{"remoteId":"drive-own","backend":{"type":"gdrive","clientId":"YOUR_CLIENT_ID.apps.googleusercontent.com"}}
```

```json
{"remoteId":"onedrive","backend":{"type":"onedrive"}}
```

```json
{"remoteId":"dropbox","backend":{"type":"dropbox"}}
```

```json
{"remoteId":"nextcloud","backend":{"type":"webdav","endpoint":"https://cloud.example.com/remote.php/dav/files/me","username":"me","root":"/Lapis"}}
```

```json
{"remoteId":"nas","encryption":"none","backend":{"type":"fs","root":"/mnt/nas/lapis"}}
```

## Limits

| Limit | Default |
| :--- | :--- |
| Blob size | 256 MiB |
| Op batch size | 16 MiB |
| Batches per `pull_ops` | 256 |
| Hashes per `has_blobs` | 1024 |

## Errors

Every failure is a `store.*` code: see [errors.md](errors.md).

## Known limits

- No retry, timeout or logging layer: core's scheduler retries `store.offline`.
- `status` reports no used bytes or quota (OpenDAL 0.57 exposes none).
- OpenDAL 0.57's Google Drive backend refreshes tokens with the refresh token and client secret
  in the token URL's query string (HTTPS to `oauth2.googleapis.com`). Nothing is logged locally.
- Blobs are read and written whole, not streamed or resumed. Downloads go to a uniquely named
  temp file next to the destination, then are renamed over it.
- Derived keys are wiped from memory on drop (`zeroize`); copies made inside the AEAD, HKDF and
  keychain libraries are outside its reach.
