# `lapis-remote-store` errors

Two layers of codes:

- The library's `store.*` codes: every failure is a `StoreError { code, message }`
  (`src/error.rs`). Messages never contain secrets and are cut to 2 KiB.
  `ErrorCode::retryable` is true only for `store.offline`.
- The wire's `remote.*` codes (`src/wire/error.rs`), sent by the sidecar as JSON-RPC
  [`-32000`](#-32000) with `data.code` and `data.retryable`: see [Wire codes](#wire-codes). The
  engine acts on them as [lapis-sync.md section 6.3][sync] says.

All codes match `^[a-z0-9][a-z0-9._-]{0,63}$`, as the sidecar protocol requires.

## Library codes

### `store.auth-required`

**Since** 0.1.0 (unreleased)

**Params** n/a

**Result** n/a

**Errors** Retryable: no. The backend rejected the credentials (OpenDAL `PermissionDenied`), a drive backend has no refresh token yet, an S3 remote has no secret key or a WebDAV remote no password (since 0.1.0-beta.1; was `store.config`), or the stored refresh token was issued to a different OAuth client than the one now in use (`oauth-client-id` differs).

**Events** n/a

**Example** `store.auth-required: not authorized yet; run the authorization flow`

**Notes** Run the authorization flow again; after a client change it binds the new token to the new client. `status` state `authRequired`.

### `store.locked`

**Since** 0.1.0 (unreleased)

**Params** n/a

**Result** n/a

**Errors** Retryable: no. An encrypted remote has no stored key (`passphrase needed`), the stored key does not open the verifier, or the stored key is malformed. An unreachable keychain is [`store.secret-store-unavailable`](#storesecret-store-unavailable) since 0.1.0-beta.1.

**Events** n/a

**Example** `store.locked: passphrase needed`

**Notes** Unlock with the passphrase. `status` state `locked`; on the wire [`remote.locked`](#remotelocked).

### `store.not-initialized`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** Retryable: no. The remote has no `lapis/v1/format.json`: nothing is set up there yet (before 0.1.0-beta.1 this was `store.not-found`).

**Events** n/a

**Example** `store.not-initialized: nothing is set up here yet`

**Notes** Set the remote up with `init` (on the wire `unlock` with `create: true`; an unencrypted remote is set up by its first `status`). `status` state `error` in the library; the wire reports `locked` / [`remote.not-initialized`](#remotenot-initialized) / `create`.

### `store.secret-store-unavailable`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** Retryable: no. The OS keychain cannot be reached (keyring `NoStorageAccess` or `PlatformFailure`); before 0.1.0-beta.1 this was `store.locked`.

**Events** n/a

**Example** `store.secret-store-unavailable: the OS keychain is not available`

**Notes** On Linux start a Secret Service (GNOME Keyring or KWallet). `status` state `error` (not `locked`); on the wire [`remote.secret-store-unavailable`](#remotesecret-store-unavailable).

### `store.wrong-passphrase`

**Since** 0.1.0 (unreleased)

**Params** n/a

**Result** n/a

**Errors** Retryable: no. `unlock` (or `init` on an existing remote) with a passphrase that does not open the verifier.

**Events** n/a

**Example** `store.wrong-passphrase: the passphrase is not correct`

**Notes** Enter the passphrase the remote was created with. There is no recovery without it. Not reported by `status`.

### `store.offline`

**Since** 0.1.0 (unreleased)

**Params** n/a

**Result** n/a

**Errors** Retryable: yes. The backend reported a temporary failure or rate limiting, or the token endpoint could not be reached or timed out.

**Events** n/a

**Example** `store.offline: token endpoint unreachable: <reason>`

**Notes** The only retryable code; core's scheduler retries. `status` state `offline`.

### `store.not-found`

**Since** 0.1.0 (unreleased)

**Params** n/a

**Result** n/a

**Errors** Retryable: no. `get_blob` asked for a blob that is not on the remote, or the backend reported a missing object. A remote without `lapis/v1/format.json` is [`store.not-initialized`](#storenot-initialized) since 0.1.0-beta.1.

**Events** n/a

**Example** `store.not-found: blob aaaa… is not on the remote`

**Notes** For a blob, push it from a device that has it. On the wire [`remote.blob-not-found`](#remoteblob-not-found) in `getBlob`, else [`remote.not-found`](#remotenot-found).

### `store.integrity`

**Since** 0.1.0 (unreleased)

**Params** n/a

**Result** n/a

**Errors** Retryable: no. An object failed authentication (tampered, truncated, or moved to another key), a downloaded blob does not match its BLAKE3 hash, or a local file does not match the hash given to `put_blob`.

**Events** n/a

**Example** `store.integrity: file content does not match hash`

**Notes** Nothing is written locally. Re-upload the blob from a good copy. Not reported by `status`.

### `store.too-large`

**Since** 0.1.0 (unreleased)

**Params** n/a

**Result** n/a

**Errors** Retryable: no. A blob file or remote blob is over the blob limit (256 MiB), or an op batch is over the batch limit (16 MiB). Checked before any upload or download.

**Events** n/a

**Example** `store.too-large: batch is 20000000 bytes, the limit is 16777216`

**Notes** Split the batch; larger blobs need the streaming upload of a later version. Not reported by `status`.

### `store.config`

**Since** 0.1.0 (unreleased)

**Params** n/a

**Result** n/a

**Errors** Retryable: no. The config is invalid: an empty required field, an endpoint that is not an http(s) URL, a plain-http WebDAV endpoint that is not localhost, a root with `..`, a `clientId` over 256 bytes or with whitespace, an OAuth client without the client secret Google Drive and Dropbox need (host-supplied or the override's), or OpenDAL rejected the config.

**Events** n/a

**Example** `store.config: bucket is empty`

**Notes** Fix the remote config. `status` state `error`. A missing S3 secret key or WebDAV password is [`store.auth-required`](#storeauth-required) since 0.1.0-beta.1.

### `store.format-mismatch`

**Since** 0.1.0 (unreleased)

**Params** n/a

**Result** n/a

**Errors** Retryable: no. `format.json` is not valid, has a `v` other than 1, uses another encryption mode than the local config, lacks the KDF or verifier, or has KDF parameters out of range; or another device initialized the remote at the same time with another passphrase.

**Events** n/a

**Example** `store.format-mismatch: remote uses encryption none, this config says xchacha20poly1305-argon2id`

**Notes** Match the local `encryption` to the remote, or use another root. `status` state `error`.

### `store.bad-request`

**Since** 0.1.0 (unreleased)

**Params** n/a

**Result** n/a

**Errors** Retryable: no. Invalid caller input: a bad remote, device or batch id, an invalid host OAuth client for the remote's provider, an OAuth client for another provider, a device name over 256 bytes, a hash that is not 64 lowercase hex, a malformed cursor, too many hashes, a relative or parentless destination, a missing or unexpected passphrase.

**Events** n/a

**Example** `store.bad-request: cursor is not valid`

**Notes** A caller bug; fix the request. Not reported by `status`.

### `store.oauth`

**Since** 0.1.0 (unreleased)

**Params** n/a

**Result** n/a

**Errors** Retryable: no. The authorization flow failed: the provider returned an error, the `state` did not match, no code arrived, the loopback port could not be bound, the browser did not come back in time, or the token response was not usable (no JSON, an error, no refresh token).

**Events** n/a

**Example** `store.oauth: access_denied: User denied`

**Notes** Start the authorization again; for Google, a missing refresh token needs the old grant revoked first. Not reported by `status`.

### `store.oauth-client-missing`

**Since** 0.1.0 (unreleased)

**Params** n/a

**Result** n/a

**Errors** Retryable: no. A Google Drive, OneDrive or Dropbox backend has no OAuth client: the host supplied none for the provider and `backend.clientId` is not set.

**Events** n/a

**Example** `store.oauth-client-missing: no OAuth client for gdrive: the host supplies none and backend.clientId is not set`

**Notes** The host must list the provider in `oauthClients`, or the user sets `clientId` (advanced). On the wire [`remote.oauth-client-missing`](#remoteoauth-client-missing). `status` state `error`.

### `store.io`

**Since** 0.1.0 (unreleased)

**Params** n/a

**Result** n/a

**Errors** Retryable: no. A local file could not be read or written (the destination of `get_blob`, the source of `put_blob`), the OS random source failed, or a background task failed.

**Events** n/a

**Example** `store.io: /home/me/out.bin: Permission denied (os error 13)`

**Notes** Check the local path and disk. `status` state `error`.

### `store.backend`

**Since** 0.1.0 (unreleased)

**Params** n/a

**Result** n/a

**Errors** Retryable: no. Any other backend failure (OpenDAL `Unexpected` and the like), a concurrent push from the same device, or a keychain request that was rejected.

**Events** n/a

**Example** `store.backend: concurrent push from the same device`

**Notes** Retry later or check the backend. `status` state `error`.

## Wire codes

What the sidecar answers (`src/wire/error.rs`). Library codes map like this; the message is
the library's message:

| Library | Wire |
| :--- | :--- |
| `store.auth-required` | `remote.auth-required` |
| `store.locked` | `remote.locked` |
| `store.not-initialized` | `remote.not-initialized` |
| `store.secret-store-unavailable` | `remote.secret-store-unavailable` |
| `store.wrong-passphrase` | `remote.wrong-passphrase` |
| `store.offline` | `remote.offline` (the only one with `retryable: true`) |
| `store.not-found` | `remote.blob-not-found` in `getBlob`, else `remote.not-found` |
| `store.integrity` | `remote.integrity` |
| `store.too-large` | `remote.too-large` |
| `store.config` | `remote.invalid-config` (`data.paths` from `configure`, else `[]`) |
| `store.format-mismatch` | `remote.format-mismatch` |
| `store.bad-request` | `remote.bad-request` |
| `store.oauth` | `remote.oauth` |
| `store.oauth-client-missing` | `remote.oauth-client-missing` |
| `store.io` | `remote.io` |
| `store.backend` | `remote.failed` |

Only the wire produces `remote.unknown-instance`, `remote.already-initialized` and
`remote.cursor-expired`. This store never sends `remote.blob-unavailable` (an absent blob is
permanent: blobs are pushed before their ops and remotes only grow) or `remote.quota-exceeded`
(OpenDAL 0.57 reports no quota; a provider's quota error arrives as `remote.failed`).

### `-32000`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** Every failure of a known method: `data.code` is one of the `remote.*` codes below, `data.retryable` is `true` only for `remote.offline`, and `remote.invalid-config` from `configure` adds `data.paths`.

**Events** n/a

**Example** `{"code":-32000,"message":"passphrase needed","data":{"code":"remote.locked","retryable":false}}`

**Notes** The message is for people and never holds secrets.

### `-32601`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** A method this sidecar does not have (`compact`, `x.*`, anything not in `METHODS`). No `data`.

**Events** n/a

**Example** `{"code":-32601,"message":"method not found"}`

**Notes** Protocol v1: new methods are additive, so the engine treats it as "not implemented".

### `remote.unknown-instance`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** Retryable: no. A call names a `remoteId` that was never configured in this process (or was forgotten).

**Events** n/a

**Example** `{"code":-32000,"message":"this remote is not configured here","data":{"code":"remote.unknown-instance","retryable":false}}`

**Notes** Core sends `configure` again and retries once.

### `remote.invalid-config`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** Retryable: no. `configure` refused the config: `data.paths` holds the JSON pointers (`/backend`, `/bucket`, `/endpoint`, …). Elsewhere a library `store.config` (for example an OAuth client without the secret Google Drive needs) with `data.paths: []`.

**Events** n/a

**Example** `{"code":-32000,"message":"bucket is empty","data":{"code":"remote.invalid-config","retryable":false,"paths":["/bucket"]}}`

**Notes** Core fails `add_remote`/`update_remote` with the paths, else sets state `error`. `status` action `editConfig`.

### `remote.auth-required`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** Retryable: no. The backend rejected the credentials, a drive remote is not signed in (or its token belongs to another OAuth client), or an S3/WebDAV remote has no secret.

**Events** n/a

**Example** `{"code":-32000,"message":"not authorized yet; run the authorization flow","data":{"code":"remote.auth-required","retryable":false}}`

**Notes** Core stops the pass and waits for the user: `authorize` (drives) or edit the config (S3, WebDAV).

### `remote.locked`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** Retryable: no. An encrypted remote whose key is not held (after `lock`, or the held key does not open this remote).

**Events** n/a

**Example** `{"code":-32000,"message":"passphrase needed","data":{"code":"remote.locked","retryable":false}}`

**Notes** Core stops the pass and waits for `unlock`.

### `remote.secret-store-unavailable`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** Retryable: no. The OS keychain cannot be reached (`store.secret-store-unavailable`).

**Events** n/a

**Example** `{"code":-32000,"message":"the OS keychain is not available","data":{"code":"remote.secret-store-unavailable","retryable":false}}`

**Notes** Core stops the pass and waits for the user. `status` state `error`, not `locked`.

### `remote.wrong-passphrase`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** Retryable: no. `unlock` with a passphrase that does not open the remote.

**Events** n/a

**Example** `{"code":-32000,"message":"the passphrase is not correct","data":{"code":"remote.wrong-passphrase","retryable":false}}`

**Notes** `unlock` failed; ask again.

### `remote.not-initialized`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** Retryable: no. `unlock` with `create: false` (or an op call) on a remote with nothing set up.

**Events** n/a

**Example** `{"code":-32000,"message":"nothing is set up here yet","data":{"code":"remote.not-initialized","retryable":false}}`

**Notes** `unlock` failed; set up with `create: true`.

### `remote.already-initialized`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** Retryable: no. `unlock` with `create: true` on a remote that is set up.

**Events** n/a

**Example** `{"code":-32000,"message":"encryption is already set up on this remote","data":{"code":"remote.already-initialized","retryable":false}}`

**Notes** `unlock` failed; open it with `create: false`.

### `remote.offline`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** Retryable: yes. The backend reported a temporary failure or rate limiting, or a token endpoint was unreachable.

**Events** n/a

**Example** `{"code":-32000,"message":"<backend message>","data":{"code":"remote.offline","retryable":true}}`

**Notes** `retryable: true`: core stops the pass and retries with backoff. `status` state `offline`.

### `remote.cursor-expired`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** Retryable: no. `pullOps` with `""` or a cursor this store did not issue (this store never compacts, so its own cursors never expire).

**Events** n/a

**Example** `{"code":-32000,"message":"the cursor is not valid here","data":{"code":"remote.cursor-expired","retryable":false}}`

**Notes** Core pulls again from `null`.

### `remote.blob-not-found`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** Retryable: no. `getBlob` of a blob this remote does not have.

**Events** n/a

**Example** `{"code":-32000,"message":"blob aaaa… is not on the remote","data":{"code":"remote.blob-not-found","retryable":false}}`

**Notes** Core tries other instances.

### `remote.not-found`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** Retryable: no. Outside `getBlob`: the backend reported a missing object.

**Events** n/a

**Example** `{"code":-32000,"message":"<backend message>","data":{"code":"remote.not-found","retryable":false}}`

**Notes** A failed pass, passed through.

### `remote.too-large`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** Retryable: no. A blob over 256 MiB (`putBlob` file, or a stored object on `getBlob`).

**Events** n/a

**Example** `{"code":-32000,"message":"the blob is 300000000 bytes, the limit is 268435456","data":{"code":"remote.too-large","retryable":false}}`

**Notes** Core marks the blob unpushable to this instance; no retry.

### `remote.integrity`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** Retryable: no. `putBlob` content does not hash to `hash`, or a downloaded object fails authentication or its hash (nothing is written).

**Events** n/a

**Example** `{"code":-32000,"message":"file content does not match hash","data":{"code":"remote.integrity","retryable":false}}`

**Notes** A failed pass; re-upload from a good copy.

### `remote.format-mismatch`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** Retryable: no. `lapis/v1/format.json` is unreadable or uses the other encryption mode, or another device set up the remote at the same time with another passphrase.

**Events** n/a

**Example** `{"code":-32000,"message":"remote uses encryption none, this config says xchacha20poly1305-argon2id","data":{"code":"remote.format-mismatch","retryable":false}}`

**Notes** A failed pass; `status` action `editConfig`.

### `remote.bad-request`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** Retryable: no. Malformed params (missing members, bad ids or hashes, a relative path, `sizeBytes` that differs from the file, over 1000 hashes, op JSON over 6 MiB), `pushOps` before `initialize`, `authorize` on a storage without sign-in, or an invalid host OAuth client.

**Events** n/a

**Example** `{"code":-32000,"message":"invalid params: missing or mistyped member","data":{"code":"remote.bad-request","retryable":false}}`

**Notes** A caller or host bug; a failed pass.

### `remote.oauth`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** Retryable: no. The OAuth flow could not start: the loopback port is busy (Dropbox needs 53682).

**Events** n/a

**Example** `{"code":-32000,"message":"cannot listen on 127.0.0.1 port 53682: <reason>","data":{"code":"remote.oauth","retryable":false}}`

**Notes** Flow failures after `authorize` answered arrive as `authorized {ok: false}` instead.

### `remote.oauth-client-missing`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** Retryable: no. A Google Drive, OneDrive or Dropbox remote has no OAuth client: none in the call, the instance or the host params, and no `clientId`.

**Events** n/a

**Example** `{"code":-32000,"message":"no OAuth client for gdrive: the host supplies none and backend.clientId is not set","data":{"code":"remote.oauth-client-missing","retryable":false}}`

**Notes** The host must supply `oauthClients` for the provider (or the user sets `clientId`). `status` state `error`, action `editConfig`.

### `remote.io`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** Retryable: no. A local file could not be read or written (`putBlob` source, `getBlob` destination), or a background task failed.

**Events** n/a

**Example** `{"code":-32000,"message":"<path>: <reason>","data":{"code":"remote.io","retryable":false}}`

**Notes** A failed pass; check the staging folder.

### `remote.failed`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** Retryable: no. Any other backend failure (`store.backend`), or an answer over the 8 MiB line limit.

**Events** n/a

**Example** `{"code":-32000,"message":"the response is too large","data":{"code":"remote.failed","retryable":false}}`

**Notes** A failed pass, passed through.

[sync]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.10/protocol/v1/lapis-sync.md#63-framing
