# `lapis-remote-store` errors

Every failure is a `StoreError { code, message }` (`src/error.rs`). The JSON-RPC envelope is
TODO until core's Remote contract (P4-core-06); presumably `-32000` with `data.code`, as in the
other extensions. Codes are kebab-case because the sidecar protocol requires `data.code` to
match `^[a-z0-9][a-z0-9._-]{0,63}$`. Messages never contain secrets and are cut to 2 KiB.
`ErrorCode::retryable` is true only for `store.offline`.

### `store.auth-required`

**Since** 0.1.0 (unreleased)

**Params** n/a

**Result** n/a

**Errors** Retryable: no. The backend rejected the credentials (OpenDAL `PermissionDenied`), a drive backend has no refresh token yet, or the stored refresh token was issued to a different OAuth client than the one now in use (`oauth-client-id` differs).

**Events** n/a

**Example** `store.auth-required: not authorized yet; run the authorization flow`

**Notes** Run the authorization flow again; after a client change it binds the new token to the new client. `status` state `authRequired`.

### `store.locked`

**Since** 0.1.0 (unreleased)

**Params** n/a

**Result** n/a

**Errors** Retryable: no. An encrypted remote has no stored key (`passphrase needed`), the stored key does not open the verifier, the stored key is malformed, or the OS keychain is not available.

**Events** n/a

**Example** `store.locked: passphrase needed`

**Notes** Unlock with the passphrase; on Linux start a Secret Service (GNOME Keyring or KWallet). `status` state `locked`.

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

**Errors** Retryable: no. The remote has no `lapis/v1/format.json` (not initialized), or `get_blob` asked for a blob that is not on the remote, or the backend reported a missing object.

**Events** n/a

**Example** `store.not-found: remote is not initialized; run init`

**Notes** Run `init` for a new remote; for a blob, push it from a device that has it. `status` state `error`.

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

**Errors** Retryable: no. The config is invalid: an empty required field, an endpoint that is not an http(s) URL, a plain-http WebDAV endpoint that is not localhost, a root with `..`, a `clientId` over 256 bytes or with whitespace, a missing S3 secret key or WebDAV password, an OAuth client without the client secret Google Drive and Dropbox need (host-supplied or the override's), or OpenDAL rejected the config.

**Events** n/a

**Example** `store.config: bucket is empty`

**Notes** Fix the remote config or set the missing secret. `status` state `error`.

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

**Notes** The host must list the provider in `oauthClients`, or the user sets `backend.clientId` (advanced). The Remote wire will report it as `remote.oauth-client-missing`. `status` state `error`.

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
