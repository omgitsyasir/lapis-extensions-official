# `lapis-remote-store` methods and notifications

The sidecar `lapis-remote-store` speaks the Remote protocol v1 of lapis-core `v0.1.0-beta.10`:
[lapis-sync.md section 6][sync] and the [long-lived sidecar][sidecar] rules. One process
serves every instance (`remoteId`) of the extension. `METHODS` and `NOTIFICATIONS_IN` are in
`src/wire.rs`; the handlers are in `src/wire/`.

Framing: one JSON object per line on stdin and stdout. Requests are answered in completion
order (the engine keeps up to 8 in flight). Incoming lines over 64 MiB, lines that are not a
JSON-RPC object, batch arrays and messages without `method` are skipped with one stderr line
and no answer. Outgoing lines stay under 8 MiB (a larger answer becomes
[`remote.failed`](errors.md#remotefailed)). Unknown params are ignored. Every error is
[`-32000`](errors.md#-32000) with `data.code` and `data.retryable`, or
[`-32601`](errors.md#-32601) for a method this sidecar does not have (`compact`, `x.*`, any
other name). A call naming a `remoteId` that was not configured fails with
[`remote.unknown-instance`](errors.md#remoteunknown-instance) (the engine configures it again
and retries once). Core's fixtures for every exchange are vendored in
`fixtures/core/sidecar/` and replayed by `tests/conformance_*.rs`.

### `initialize`

**Since** 0.1.0-beta.1

**Params** `{protocolVersion: 1, kind: "Remote", deviceId, engineVersion, remoteIds, hostParams}`.
`deviceId` (1 to 64 of `[A-Za-z0-9_-]`) names this device's op batches on every remote.
`hostParams.oauthClients` (the host's OAuth clients keyed `gdrive`, `onedrive`, `dropbox`) is
kept for later `configure`/`authorize`; other members of `hostParams` are ignored. A malformed
`oauthClients` reads as absent (one stderr line, no values). `remoteIds` is not used.

**Result** `{"protocolVersion": 1}`: the version this sidecar speaks, whatever the host sent.
The host checks it (another answer is core's `extension.protocolMismatch`; fixture
`initialize/protocol-mismatch.json`, replayed here as a shape check).

**Errors** [`remote.bad-request`](errors.md#remotebad-request) for a malformed `deviceId`.

**Events** n/a

**Example** `{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":1,"kind":"Remote","deviceId":"9e2a0000-0000-4000-8000-000000000001","engineVersion":"0.1.0-beta.9","remoteIds":["3c1d0000-0000-4000-8000-000000000001"],"hostParams":{}}}`
answers `{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}` (fixture `initialize/ok.json`).

**Notes** Host params are never logged. Calls that need the device id (`pushOps`) fail with
`remote.bad-request` until `initialize` ran.

### `configure`

**Since** 0.1.0-beta.1

**Params** `{remoteId, config, secrets, oauthClients?}`. `config` is the flat
[instance config](manifest.md#instance-config) without secrets; `secrets` maps the pointers
`/secretAccessKey`, `/password` and `/clientSecret` to strings (other members are ignored).
A top-level `oauthClients` (host params merged in by the engine) wins over the copy from
`initialize`/`hostParamsChanged` and is kept with the instance.

**Result** `{}`. A valid config always succeeds, also without a token, key or secret: the store
that cannot be built yet keeps its error and [`status`](#status) reports it
(`authRequired`, `locked` or `error`).

**Errors** [`remote.invalid-config`](errors.md#remoteinvalid-config) with `data.paths` (JSON
pointers such as `/bucket`, `/backend`, `/endpoint`); nothing is kept then.
[`remote.bad-request`](errors.md#remotebad-request) for a malformed `remoteId`.

**Events** n/a

**Example** `{"jsonrpc":"2.0","id":2,"method":"configure","params":{"remoteId":"3c1d…","config":{"backend":"s3","bucket":"","region":"auto","accessKeyId":"k"},"secrets":{}}}`
answers `{"jsonrpc":"2.0","id":2,"error":{"code":-32000,"message":"bucket is empty","data":{"code":"remote.invalid-config","retryable":false,"paths":["/bucket"]}}}`.

**Notes** Configuring a `remoteId` again replaces its instance (the engine does so after
`hostParamsChanged`). Engine-held secrets stay in memory only and are never written.

### `forget`

**Since** 0.1.0-beta.1

**Params** `{remoteId}`.

**Result** `{}`, also for an unknown `remoteId`.

**Errors** [`remote.secret-store-unavailable`](errors.md#remotesecret-store-unavailable) when the
OS keychain cannot be reached.

**Events** n/a

**Example** `{"jsonrpc":"2.0","id":2,"method":"forget","params":{"remoteId":"3c1d…"}}` answers
`{"jsonrpc":"2.0","id":2,"result":{}}`.

**Notes** Stops a running [`authorize`](#authorize) flow, drops the instance and deletes the
sidecar's keychain entries of the remote (`key`, `refresh-token`, `oauth-client-id` and the
legacy names). Data on the remote itself is not touched. Entries of remotes missing from
`initialize.remoteIds` are not swept (the keychain cannot be listed).

### `authorize`

**Since** 0.1.0-beta.1

**Params** `{remoteId, oauthClients?}`. The OAuth client is, in order: the user's `clientId`
(with `/clientSecret`) from the instance config, the call's top-level `oauthClients`, the one
the instance was configured with.

**Result** `{"authUrl": "<provider URL>"}` for the host to open in a browser. The flow then
waits in the background (10 minutes) for the loopback redirect, exchanges the code with PKCE
and stores the refresh token, and ends with [`authorized`](#authorized).

**Errors** [`remote.bad-request`](errors.md#remotebad-request) for a backend without sign-in
(S3, WebDAV, fs) or an invalid host client;
[`remote.oauth-client-missing`](errors.md#remoteoauth-client-missing);
[`remote.oauth`](errors.md#remoteoauth) when the loopback port cannot be bound (Dropbox needs
port 53682 free).

**Events** [`authorized`](#authorized).

**Example** `{"jsonrpc":"2.0","id":2,"method":"authorize","params":{"remoteId":"3c1d…"}}` answers
`{"jsonrpc":"2.0","id":2,"result":{"authUrl":"https://accounts.google.com/o/oauth2/v2/auth?response_type=code&client_id=…"}}`.

**Notes** A second `authorize` for the same remote replaces the first; `forget`, `shutdown` and
a restart drop a flow silently. The authorization code, tokens and client secret are never
logged or sent in a message. OAuth setup per provider: [README.md](README.md#oauth-setup).
When a `configure` replaced the instance while the flow ran, the instance current at the end is
rebuilt with the new token, so `status` agrees with `authorized` (since 0.1.0-beta.2; before,
it stayed `authRequired` until the next `configure`).

### `test`

**Since** 0.1.0-beta.1

**Params** `{remoteId}`.

**Result** `{"ok": true}`, or `{"ok": false, "message": "<for people>"}` when the store cannot be
built (missing token, secret or client) or a non-recursive list of the root fails (unreachable,
wrong credentials, a missing S3 bucket, a local folder that is a file). No key is needed.

**Errors** [`remote.unknown-instance`](errors.md#remoteunknown-instance) only.

**Events** n/a

**Example** `{"jsonrpc":"2.0","id":3,"method":"test","params":{"remoteId":"3c1d…"}}` answers
`{"jsonrpc":"2.0","id":3,"result":{"ok":false,"message":"the storage folder is a file, not a folder"}}`.

**Notes** Writes nothing.

### `unlock`

**Since** 0.1.0-beta.1

**Params** `{remoteId, passphrase, create}`.

**Result** `{}`. Encrypted remote: `create: true` sets up encryption on an empty remote
(Argon2id; the derived key is kept in the keychain); `create: false` checks the passphrase and
keeps the key. Unencrypted remote: the passphrase is ignored; `create: true` sets it up,
`create: false` succeeds once it is set up.

**Errors** [`remote.already-initialized`](errors.md#remotealready-initialized) (`create: true`
on a set-up remote), [`remote.not-initialized`](errors.md#remotenot-initialized)
(`create: false` on an empty one), [`remote.wrong-passphrase`](errors.md#remotewrong-passphrase),
[`remote.format-mismatch`](errors.md#remoteformat-mismatch) (another device created it at the
same time with another passphrase), [`remote.bad-request`](errors.md#remotebad-request) (empty
passphrase for create), [`remote.secret-store-unavailable`](errors.md#remotesecret-store-unavailable),
and the store's build error.

**Events** n/a

**Example** `{"jsonrpc":"2.0","id":15,"method":"unlock","params":{"remoteId":"3c1d…","passphrase":"…","create":false}}`
on an empty remote answers `{"jsonrpc":"2.0","id":15,"error":{"code":-32000,"message":"nothing is set up here yet","data":{"code":"remote.not-initialized","retryable":false}}}`.

**Notes** The passphrase is never logged or kept beyond the call.

### `lock`

**Since** 0.1.0-beta.1

**Params** `{remoteId}`.

**Result** `{}`. Deletes the derived key; the instance stays and `status` reads `locked`.

**Errors** [`remote.secret-store-unavailable`](errors.md#remotesecret-store-unavailable).

**Events** n/a

**Example** `{"jsonrpc":"2.0","id":2,"method":"lock","params":{"remoteId":"3c1d…"}}` answers
`{"jsonrpc":"2.0","id":2,"result":{}}`.

**Notes** On an unencrypted remote it has no effect.

### `status`

**Since** 0.1.0-beta.1

**Params** `{remoteId}`.

**Result** `{state, code?, action?, message?}`; `usedBytes`, `quotaBytes` and `detail` are never
sent (OpenDAL 0.57 reports no usage). States and actions:

| Cause | `state` | `code` | `action` |
| :--- | :--- | :--- | :--- |
| Ready | `ok` | | |
| Drive backend not signed in, or token of another client | `authRequired` | `remote.auth-required` | `authorize` |
| S3 secret key or WebDAV password not set | `authRequired` | `remote.auth-required` | `editConfig` |
| Encrypted remote, key not held | `locked` | `remote.locked` | `unlock` |
| Encrypted remote, nothing set up yet | `locked` | `remote.not-initialized` | `create` |
| Keychain unreachable | `error` | `remote.secret-store-unavailable` | |
| Unreachable now | `offline` | `remote.offline` | |
| No OAuth client | `error` | `remote.oauth-client-missing` | `editConfig` |
| Invalid config, other encryption mode on the remote | `error` | `remote.invalid-config`, `remote.format-mismatch` | `editConfig` |
| Anything else | `error` | its code | |

**Errors** [`remote.unknown-instance`](errors.md#remoteunknown-instance) only.

**Events** n/a

**Example** `{"jsonrpc":"2.0","id":2,"method":"status","params":{"remoteId":"3c1d…"}}` answers
`{"jsonrpc":"2.0","id":2,"result":{"state":"authRequired","code":"remote.auth-required","action":"authorize","message":"not authorized yet; run the authorization flow"}}`.

**Notes** An unencrypted remote with nothing set up is set up by its first `status` (it needs
no passphrase), which writes `lapis/v1/format.json`.

### `pushOps`

**Since** 0.1.0-beta.1

**Params** `{remoteId, batchId, ops: [Op]}`.

**Result** `{"accepted": <ops.length>}`. The batch is stored as the JSON text `[op1,op2,…]`
with every op's text exactly as received, as one object of this device (`deviceId` from
`initialize`). Idempotent by `batchId`: a batch already stored is not written again. An empty
`ops` writes nothing and answers `{"accepted": 0}`.

**Errors** [`remote.bad-request`](errors.md#remotebad-request) (before `initialize`, a malformed
`batchId`, op JSON over 6 MiB), [`remote.locked`](errors.md#remotelocked),
[`remote.not-initialized`](errors.md#remotenot-initialized),
[`remote.offline`](errors.md#remoteoffline), [`remote.failed`](errors.md#remotefailed).

**Events** n/a

**Example** `{"jsonrpc":"2.0","id":4,"method":"pushOps","params":{"remoteId":"3c1d…","batchId":"7f9c0000-0000-4000-8000-000000000001","ops":[{…},{…}]}}`
answers `{"jsonrpc":"2.0","id":4,"result":{"accepted":2}}`.

**Notes** On backends without conditional create (Google Drive, OneDrive, Dropbox, WebDAV) the
library's race window for two pushes of one device remains ([README.md](README.md#bucket-layout)).

### `pullOps`

**Since** 0.1.0-beta.1

**Params** `{remoteId, cursor: string | null, limit}` (`limit` defaults to 2000).

**Result** `{ops, cursor, more}`. Batches in (device, seq) order after `cursor` (`null` from the
beginning), op text as pushed. A page holds whole batches, at most `limit` ops and 6 MiB of op
JSON, except that the first batch of a page always fits. `cursor` is opaque printable ASCII
(base64url), never empty. A stored batch that is not a JSON array, or over 7 MiB, is skipped
with a [`log`](#log) line and the cursor moves past it.

**Errors** [`remote.cursor-expired`](errors.md#remotecursor-expired) for `""` or a cursor this
store did not issue; [`remote.locked`](errors.md#remotelocked),
[`remote.offline`](errors.md#remoteoffline), [`remote.failed`](errors.md#remotefailed).

**Events** [`log`](#log).

**Example** `{"jsonrpc":"2.0","id":5,"method":"pullOps","params":{"remoteId":"3c1d…","cursor":null,"limit":2000}}`
answers `{"jsonrpc":"2.0","id":5,"result":{"ops":[{…}],"cursor":"eyJ2IjoxLCJoZWFkcyI6eyI5ZTJh…","more":false}}`.

**Notes** The store never compacts, so a cursor it issued never expires.

### `hasBlobs`

**Since** 0.1.0-beta.1

**Params** `{remoteId, hashes: [hex]}`, at most 1000 plaintext BLAKE3 hex hashes.

**Result** `{"present": [hex]}`: the asked hashes already stored, in input order, without
duplicates. Up to 16 are checked at once.

**Errors** [`remote.bad-request`](errors.md#remotebad-request) (over 1000, malformed hash),
[`remote.locked`](errors.md#remotelocked), [`remote.offline`](errors.md#remoteoffline).

**Events** n/a

**Example** `{"jsonrpc":"2.0","id":7,"method":"hasBlobs","params":{"remoteId":"3c1d…","hashes":["aaaa…","bbbb…"]}}`
answers `{"jsonrpc":"2.0","id":7,"result":{"present":["aaaa…"]}}`.

**Notes** Encrypted remotes name blobs by a keyed hash; the wire still speaks plaintext hashes.

### `putBlob`

**Since** 0.1.0-beta.1

**Params** `{remoteId, hash, sizeBytes, path}`; `path` is absolute (in the staging `up/` folder).

**Result** `{}`. Idempotent by hash: a blob already stored is success. The file is only read.

**Errors** [`remote.bad-request`](errors.md#remotebad-request) (relative path, size differs from
`sizeBytes`, malformed hash), [`remote.too-large`](errors.md#remotetoo-large) (over 256 MiB),
[`remote.integrity`](errors.md#remoteintegrity) (content does not hash to `hash`),
[`remote.io`](errors.md#remoteio), [`remote.locked`](errors.md#remotelocked),
[`remote.offline`](errors.md#remoteoffline).

**Events** [`progress`](#progress): `bytesDone` 0 before the upload and `sizeBytes` after it.

**Example** `{"jsonrpc":"2.0","id":8,"method":"putBlob","params":{"remoteId":"3c1d…","hash":"bbbb…","sizeBytes":4096,"path":"/…/up/bbbb…"}}`
answers `{"jsonrpc":"2.0","id":8,"result":{}}`.

**Notes** Blobs are read whole into memory (no streaming or resume).

### `getBlob`

**Since** 0.1.0-beta.1

**Params** `{remoteId, hash, path}`; `path` is absolute and does not exist yet (in `down/`).

**Result** `{"sizeBytes": n}`. The plaintext is verified against `hash`, written to a temp file
next to `path`, synced and renamed over it.

**Errors** [`remote.blob-not-found`](errors.md#remoteblob-not-found) (not on this remote),
[`remote.integrity`](errors.md#remoteintegrity) (nothing is written),
[`remote.too-large`](errors.md#remotetoo-large), [`remote.io`](errors.md#remoteio),
[`remote.bad-request`](errors.md#remotebad-request), [`remote.locked`](errors.md#remotelocked),
[`remote.offline`](errors.md#remoteoffline).

**Events** [`progress`](#progress): one, `bytesDone` = `bytesTotal` = size, before the result.

**Example** `{"jsonrpc":"2.0","id":9,"method":"getBlob","params":{"remoteId":"3c1d…","hash":"aaaa…","path":"/…/down/aaaa…"}}`
answers `{"jsonrpc":"2.0","id":9,"result":{"sizeBytes":512}}`.

**Notes** Once cancelled ([`$/cancel`](#cancel)) it never touches `path`: a cancel flag is
checked right before the rename and the temp file is removed.

### `$/cancel`

**Since** 0.1.0-beta.1

**Params** `{id}`: the JSON-RPC id of a running request.

**Result** n/a (a notification). The request is given up and never answered.

**Errors** n/a; unknown or finished ids are ignored.

**Events** n/a

**Example** `{"jsonrpc":"2.0","method":"$/cancel","params":{"id":5}}`

**Notes** Other requests go on (fixture `remote-cancel/cancel.json`).

### `shutdown`

**Since** 0.1.0-beta.1

**Params** none.

**Result** n/a (a notification). The sidecar stops reading, drops `authorize` flows, cancels
running requests, flushes stdout and exits 0, well within core's 10 s. The end of stdin does
the same.

**Errors** n/a

**Events** n/a

**Example** `{"jsonrpc":"2.0","method":"shutdown"}`

**Notes** Held keys stay in the keychain; unlocking is not needed after a restart.

### `hostParamsChanged`

**Since** 0.1.0-beta.1

**Params** `{hostParams}`: the whole new host params object.

**Result** n/a (a notification). Replaces the held `oauthClients` copy (a missing member means
none). Instances are not rebuilt: the engine follows with `configure` for every instance,
which uses the new copy.

**Errors** n/a; a malformed object is logged to stderr (without values) and ignored.

**Events** n/a

**Example** `{"jsonrpc":"2.0","method":"hostParamsChanged","params":{"hostParams":{"oauthClients":{"gdrive":{"clientId":"…"}}}}}`

**Notes** Never restarts the process; host params are never logged.

### `authorized`

**Since** 0.1.0-beta.1

**Params** `{remoteId, ok, message?}`, sent by the sidecar when an [`authorize`](#authorize)
flow ends: `ok: true` after the refresh token was stored, `ok: false` with a message when the
user denied access, the browser did not come back in 10 minutes, or the token exchange failed.

**Result** n/a (a notification).

**Errors** n/a

**Events** n/a

**Example** `{"jsonrpc":"2.0","method":"authorized","params":{"remoteId":"3c1d…","ok":false,"message":"access_denied"}}`

**Notes** The engine refreshes `status` itself; the sidecar sends no `statusChanged`.

### `progress`

**Since** 0.1.0-beta.1

**Params** `{requestId, bytesDone, bytesTotal}`; `requestId` is the JSON-RPC id of the
`putBlob` or `getBlob` it belongs to.

**Result** n/a (a notification).

**Errors** n/a

**Events** n/a

**Example** `{"jsonrpc":"2.0","method":"progress","params":{"requestId":8,"bytesDone":0,"bytesTotal":4096}}`

**Notes** At most two per request, so always within core's 4 per second.

### `log`

**Since** 0.1.0-beta.1

**Params** `{line}`: a line for the engine log.

**Result** n/a (a notification).

**Errors** n/a

**Events** n/a

**Example** `{"jsonrpc":"2.0","method":"log","params":{"line":"skipped stored op batch 3 of device 9e2a…: not a sendable JSON array"}}`

**Notes** Sent when `pullOps` skips an unreadable stored batch; names only the device id and
seq. Other diagnostics go to stderr. Never holds secrets.

[sync]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.10/protocol/v1/lapis-sync.md#6-remote-sidecar-protocol-p4-core-06
[sidecar]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.10/protocol/v1/lapis-extension-sidecar.md#long-lived-sidecars-remote
