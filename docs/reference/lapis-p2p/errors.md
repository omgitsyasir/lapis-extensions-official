# `lapis-p2p` errors

Every error is one response line (`src/wire.rs`, `Out::error`):

```json
{"jsonrpc":"2.0","id":1,"error":{"code":-32000,"message":"<text>","data":{"code":"p2p.<name>","retryable":<bool>,"action":"<text>"}}}
```

`action` is present only where listed below. `retryable` and `action` come from
`src/error.rs`. Daemon failure texts are mapped by `src/failure.rs` (`classify`): a reason
containing "share not available" is `p2p.share-unavailable`; "source changed", "different
content" or "mismatch" is `p2p.source-changed`; state `rejected` or `cancelled` not caused by
the sidecar is `p2p.cancelled-by-peer`; a disk marker ("no space left", "not enough space",
"disk full", "read-only file system", "permission denied", "access is denied") is `p2p.disk`;
anything else is `p2p.transfer-failed`. Messages are cut to 8 KiB.

Codes the host produces (`sidecar.timeout`, `sidecar.protocol`, ...) are in the protocol's
[Codes the host produces][host-codes].

### `-32000`

**Since** 0.1.0

**Params** n/a

**Result** n/a

**Errors** Carries every `p2p.*` code below; there is no other JSON-RPC code.

**Events** n/a

**Example** `{"jsonrpc":"2.0","id":1,"error":{"code":-32000,"message":"not an acquire request","data":{"code":"p2p.bad-request","retryable":false}}}`

**Notes** `RPC_CODE` in `src/error.rs`. The sidecar never answers `-32601`: an unknown method is
`p2p.bad-request`.

### `p2p.bad-request`

**Since** 0.1.0

**Params** n/a

**Result** n/a

**Errors** Retryable: no. No `action`.

**Events** n/a

**Example** `"data":{"code":"p2p.bad-request","retryable":false}` with message "stagingDir must be an absolute path"

**Notes** From `parse_request` (`src/wire.rs`): the line is not JSON, `jsonrpc` is not `"2.0"`,
`id` is not 1, the method is not in `METHODS`, `params` is missing, `protocolVersion` is not 1,
`stagingDir` is missing, not absolute or not an existing folder, or `driverState` is neither a
string nor `null`.

### `p2p.no-offer`

**Since** 0.1.0

**Params** n/a

**Result** n/a

**Errors** Retryable: no. No `action`.

**Events** n/a

**Example** `"data":{"code":"p2p.no-offer","retryable":false}` with message "no driverState"

**Notes** `driverState` is `null` or absent, over 64 KiB, not valid JSON of the expected shape,
has `v` other than 1, an invalid `peer`, or a `share` that does not match `treeHash`
(`src/state.rs`, `Problem::Missing`, mapped in `src/acquire.rs`).

### `p2p.bad-offer`

**Since** 0.1.0

**Params** n/a

**Result** n/a

**Errors** Retryable: no. No `action`.

**Events** n/a

**Example** `"data":{"code":"p2p.bad-offer","retryable":false}` with message "action executable is not a safe path: backslash"

**Notes** The offer's actions are invalid (`src/actions.rs`: more than 16, a bad member, an
unsafe path per `src/paths.rs`), or after the move an action's `executable` is missing, goes
through a link or is not a regular file (`src/finalize.rs`).

### `p2p.daemon-unavailable`

**Since** 0.1.0

**Params** n/a

**Result** n/a

**Errors** Retryable: yes. `action`: "Open Lapis and check that the P2P extension is enabled and
running."

**Events** n/a

**Example** `"data":{"code":"p2p.daemon-unavailable","retryable":true,"action":"Open Lapis and check that the P2P extension is enabled and running."}`

**Notes** No data folder, `daemon.json` missing, over 64 KiB, unreadable or unusable
(`src/daemon/info.rs`); the control socket cannot be opened; `v1.events.subscribe` fails or
times out; `v1.status` fails or names another `deviceId` (`src/daemon/rpc.rs`); a daemon call
fails or the control connection closes during the transfer (the state is saved first).

### `p2p.share-unavailable`

**Since** 0.1.0

**Params** n/a

**Result** n/a

**Errors** Retryable: no. `action`: "Ask your friend to offer the game again."

**Events** n/a

**Example** `"data":{"code":"p2p.share-unavailable","retryable":false,"action":"Ask your friend to offer the game again."}`

**Notes** The daemon's failure reason contains "share not available" (from `v1.transfer.pull`,
a `transfer.failed` event or a polled status).

### `p2p.source-changed`

**Since** 0.1.0

**Params** n/a

**Result** n/a

**Errors** Retryable: yes. No `action`.

**Events** n/a

**Example** `"data":{"code":"p2p.source-changed","retryable":true}`

**Notes** The daemon's failure reason contains "source changed", "different content" or
"mismatch".

### `p2p.cancelled-by-peer`

**Since** 0.1.0

**Params** n/a

**Result** n/a

**Errors** Retryable: no. No `action`.

**Events** n/a

**Example** `"data":{"code":"p2p.cancelled-by-peer","retryable":false}`

**Notes** The transfer ended `rejected` or `cancelled` and the sidecar did not cancel it. A
`rejected` with "ID in use" is re-pulled instead, and reported this way only after 3 pulls.

### `p2p.disk`

**Since** 0.1.0

**Params** n/a

**Result** n/a

**Errors** Retryable: no. No `action`.

**Events** n/a

**Example** `"data":{"code":"p2p.disk","retryable":false}` with message "No space left on device"

**Notes** The daemon's failure reason holds a disk marker (see the top of this page), the
receive folder `<stagingDir>/.lapis-p2p` cannot be created, or a file operation of the finalize
step fails (the message names the path).

### `p2p.transfer-failed`

**Since** 0.1.0

**Params** n/a

**Result** n/a

**Errors** Retryable: yes. No `action`.

**Events** n/a

**Example** `"data":{"code":"p2p.transfer-failed","retryable":true}` with message "the transfer disappeared from the daemon"

**Notes** Any other daemon failure reason; the transfer vanished from `v1.transfer.list`; the
pull answer is unreadable or has no id; the receive folder holds more than one item, or an
item that is not a folder, or the received tree has a `.lapis-p2p` entry at its root.

### `p2p.cancelled`

**Since** 0.1.0

**Params** n/a

**Result** n/a

**Errors** Retryable: yes. No `action`.

**Events** Preceded by `driverState` with `transferId` `null` and `phase` `pull`.

**Example** `{"jsonrpc":"2.0","id":1,"error":{"code":-32000,"message":"the transfer was cancelled","data":{"code":"p2p.cancelled","retryable":true}}}`

**Notes** The host sent [`cancel`](methods.md#cancel); the sidecar cancelled its transfer with
`v1.transfer.cancel`.

### `p2p.peer-offline`

**Since** 0.1.0

**Params** n/a

**Result** n/a

**Errors** Retryable: yes. `action`: "Ask your friend to open Lapis, then resume."

**Events** Preceded by `driverState` with `transferId` `null` and `phase` `pull`.

**Example** `"error":{"code":-32000,"message":"your friend has been offline too long","data":{"code":"p2p.peer-offline","retryable":true,"action":"Ask your friend to open Lapis, then resume."}}`

**Notes** The transfer stayed in the daemon's `waiting` state for 15 minutes; the sidecar
cancelled it with `v1.transfer.cancel`.

### `p2p.overlay-present`

**Since** 0.1.0

**Params** n/a

**Result** n/a

**Errors** Retryable: yes. No `action`.

**Events** Raised after `driverState` with `phase` `finalize`.

**Example** `"data":{"code":"p2p.overlay-present","retryable":true}` with message "your friend has an overlay applied to this game; ask them to remove it and offer again"

**Notes** Raised only in `src/finalize.rs` (`flatten`): the received folder has a
`.lapis-vanilla` entry at its root (any case), so the sender had an overlay applied. Nothing is
moved into `<stagingDir>`.

[host-codes]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.10/protocol/v1/lapis-extension-sidecar.md#codes-the-host-produces
