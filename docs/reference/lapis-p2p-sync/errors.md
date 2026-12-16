# `lapis-p2p-sync` errors

Every error is a JSON-RPC error object. `-32000` carries `data {code, retryable}` with one of
the `remote.*` codes below (`src/error.rs`), the shared vocabulary of lapis-sync.md 6.3 also
used by [lapis-remote-store](../lapis-remote-store/errors.md) where the meaning matches;
`data.paths` is never sent (the instance config is empty). Messages are for people and may
change. Only `remote.offline` and `remote.blob-unavailable` are retryable.

## Mapping from the device group

The library's [`group.*` codes](../lapis-p2p/group.md#error-codes) map as follows
(`src/error.rs`, pinned by its unit tests):

| `group.*` | `remote.*` | Retryable |
| :--- | :--- | :--- |
| `group.daemon-unavailable` | `remote.offline` | yes |
| `group.peer-offline`, `group.pending` | `remote.blob-unavailable` | yes |
| `group.not-found` | `remote.blob-not-found` | no |
| `group.too-large` | `remote.too-large` | no |
| `group.bad-request` | `remote.bad-request` | no |
| `group.integrity` | `remote.integrity` | no |
| `group.io` | `remote.io` | no |
| `group.daemon-error`, `group.config` | `remote.failed` | no |

During `getBlob` (answered at once or when parked) the adapter maps differently:
`group.integrity` (a pulled copy failed its hash), `group.peer-offline` and a
`group.not-found` while a member's blob index is not fully read become
`remote.blob-unavailable` (retryable); `group.pending` parks the request; a parked request
whose daemon is gone, or not delivered within 10 minutes, is `remote.blob-unavailable` (see
[methods.md](methods.md#getblob)).

The adapter adds `remote.unknown-instance`, `remote.daemon-not-configured`,
`remote.cursor-expired`, `remote.blob-unavailable` and `remote.blob-not-found` for its own
cases (see [methods.md](methods.md)).

## Wire codes

### `-32000`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** Every `remote.*` error below.

**Events** n/a

**Example** `{"code":-32000,"message":"...","data":{"code":"remote.offline","retryable":true}}`

**Notes** `SERVER_ERROR` in `src/wire.rs`.

### `-32601`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** A method this sidecar does not have: `authorize`, `unlock`, `lock`, `compact` or any other name.

**Events** n/a

**Example** `{"jsonrpc":"2.0","id":2,"error":{"code":-32601,"message":"method not found"}}`

**Notes** No `data`. Core treats it as the method being unsupported.

### `-32602`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** Params that cannot be decoded: not an object, a missing or mistyped member, `ops` not an array.

**Events** n/a

**Example** `{"jsonrpc":"2.0","id":2,"error":{"code":-32602,"message":"invalid params: missing or mistyped member"}}`

**Notes** No `data`; the message never repeats a value. Unknown members are ignored, not refused.

## `remote.*` codes

### `remote.unknown-instance`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** `-32000` with `data: {"code": "remote.unknown-instance", "retryable": false}`.

**Events** n/a

**Example** `{"jsonrpc":"2.0","id":5,"error":{"code":-32000,"message":"this remote is not configured here","data":{"code":"remote.unknown-instance","retryable":false}}}`

**Notes** A call names a `remoteId` that is not the bound instance. Core configures the instance again and retries once. Also the answer of a parked `getBlob` when `forget` drops it (since 0.1.0-beta.2).

### `remote.offline`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** `-32000` with `data: {"code": "remote.offline", "retryable": true}`.

**Events** n/a

**Example** `{"jsonrpc":"2.0","id":5,"error":{"code":-32000,"message":"cannot connect to the lapis-p2p daemon: ...","data":{"code":"remote.offline","retryable":true}}}`

**Notes** The lapis-p2p daemon cannot be reached (not running, connection lost); reconnects after 1 s, doubling to 30 s. Core retries later; `status` is `offline`.

### `remote.daemon-not-configured`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** `-32000` with `data: {"code": "remote.daemon-not-configured", "retryable": false}`.

**Events** n/a

**Example** `{"jsonrpc":"2.0","id":5,"error":{"code":-32000,"message":"daemon.controlAddress is not set; the launcher sets it","data":{"code":"remote.daemon-not-configured","retryable":false}}}`

**Notes** `daemon.controlAddress` is not set or not valid in the extension config. Not retryable until the config changes; `status` is `error` with `action` `editConfig`. The launcher sets the address.

### `remote.cursor-expired`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** `-32000` with `data: {"code": "remote.cursor-expired", "retryable": false}`.

**Events** n/a

**Example** `{"jsonrpc":"2.0","id":5,"error":{"code":-32000,"message":"the cursor is not valid here","data":{"code":"remote.cursor-expired","retryable":false}}}`

**Notes** `pullOps` with `""` or a cursor that does not decode. Core pulls again from `null`.

### `remote.blob-unavailable`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** `-32000` with `data: {"code": "remote.blob-unavailable", "retryable": true}`.

**Events** n/a

**Example** `{"jsonrpc":"2.0","id":5,"error":{"code":-32000,"message":"every device holding it is offline","data":{"code":"remote.blob-unavailable","retryable":true}}}`

**Notes** `getBlob` of a blob no online member can deliver now (holders offline, a copy failed its hash, or 10 minutes passed). Core retries later.

### `remote.blob-not-found`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** `-32000` with `data: {"code": "remote.blob-not-found", "retryable": false}`.

**Events** n/a

**Example** `{"jsonrpc":"2.0","id":5,"error":{"code":-32000,"message":"no member has this blob","data":{"code":"remote.blob-not-found","retryable":false}}}`

**Notes** `getBlob` of a blob no member lists while every member is online and its blob index is fully read. Core treats the blob as missing on this remote.

### `remote.too-large`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** `-32000` with `data: {"code": "remote.too-large", "retryable": false}`.

**Events** n/a

**Example** `{"jsonrpc":"2.0","id":5,"error":{"code":-32000,"message":"the blob is ... bytes, the limit is ...","data":{"code":"remote.too-large","retryable":false}}}`

**Notes** `putBlob` over the 256 MiB blob limit. 

### `remote.bad-request`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** `-32000` with `data: {"code": "remote.bad-request", "retryable": false}`.

**Events** n/a

**Example** `{"jsonrpc":"2.0","id":5,"error":{"code":-32000,"message":"batchId must be a lowercase UUID","data":{"code":"remote.bad-request","retryable":false}}}`

**Notes** A malformed value: a `batchId` that is not a lowercase UUID, a batch over 6 MiB, a relative path, a size that differs, over 1000 hashes, or any call before `initialize`. 

### `remote.integrity`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** `-32000` with `data: {"code": "remote.integrity", "retryable": false}`.

**Events** n/a

**Example** `{"jsonrpc":"2.0","id":5,"error":{"code":-32000,"message":"the file's hash differs","data":{"code":"remote.integrity","retryable":false}}}`

**Notes** `putBlob` of a file whose BLAKE3 differs from `hash`. 

### `remote.io`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** `-32000` with `data: {"code": "remote.io", "retryable": false}`.

**Events** n/a

**Example** `{"jsonrpc":"2.0","id":5,"error":{"code":-32000,"message":"...: access denied","data":{"code":"remote.io","retryable":false}}}`

**Notes** A local file could not be read or written. 

### `remote.failed`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** `-32000` with `data: {"code": "remote.failed", "retryable": false}`.

**Events** n/a

**Example** `{"jsonrpc":"2.0","id":5,"error":{"code":-32000,"message":"the response is too large","data":{"code":"remote.failed","retryable":false}}}`

**Notes** Anything else: a daemon error, a broken group config, or an answer over the 8 MiB line limit. 

