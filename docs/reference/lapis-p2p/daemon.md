# `lapis-p2p` daemon control API, as the sidecar uses it

The daemon is [lapis-p2p v0.1.0](https://github.com/omgitsyasir/lapis-p2p/tree/v0.1.0), a
separate, read-only repo that owns its API docs (control socket:
[docs/embedding.md, "Control socket"](https://github.com/omgitsyasir/lapis-p2p/blob/v0.1.0/docs/embedding.md#control-socket-any-language)).
This page lists only what `lapis-p2p-acquire` sends and reads (`src/daemon/`,
`src/session/`); other daemon methods and fields are out of scope.

## Transport

- Address: `controlAddress` from `<dataDir>/daemon.json` (see
  [Data folders](README.md#data-folders)): a named pipe on Windows, a Unix socket elsewhere.
- JSON-RPC 2.0, one JSON object per line, in both directions. Lines from the daemon are read up
  to 8 MiB; blank lines are skipped (`src/daemon/rpc.rs`).
- Two connections (`connect`): one for requests (ids from 1 upward, one request at a time) and
  one for events (subscribed with id 1). A synchronous Windows pipe handle cannot read and write
  at once, hence the split.
- On Windows, opening the pipe retries `ERROR_PIPE_BUSY` (231) with a doubling backoff from
  10 ms, capped at 100 ms, for up to 5 seconds (`src/daemon/conn.rs`).
- Each request waits at most 10 seconds for its answer (`Timing::rpc_timeout`). A timeout, a
  closed connection or a write failure is "daemon unavailable"; a JSON-RPC `error` answer keeps
  its message.

### `v1.status`

**Since** 0.1.0

**Params** `{}`

**Result** Reads `deviceId` (string) only.

**Errors** Any failure, or a `deviceId` that differs from `daemon.json`'s, is
[`p2p.daemon-unavailable`](errors.md#p2pdaemon-unavailable).

**Events** n/a

**Example** `{"jsonrpc":"2.0","id":1,"method":"v1.status","params":{}}` →
`{"jsonrpc":"2.0","id":1,"result":{"deviceId":"<device id>",...}}`

**Notes** Called once per acquire, right after the event subscription, to check the daemon is
the one `daemon.json` names.

### `v1.events.subscribe`

**Since** 0.1.0

**Params** `{"types": ["transfer.*", "events.dropped"]}`

**Result** Only success or `error` is read.

**Errors** An `error` answer, a closed connection or no answer within 10 seconds is
[`p2p.daemon-unavailable`](errors.md#p2pdaemon-unavailable) ("subscribe failed" / "subscribe
timed out").

**Events** Afterwards the daemon sends [`v1.event`](#v1event) notifications on this connection.

**Example** `{"jsonrpc":"2.0","id":1,"method":"v1.events.subscribe","params":{"types":["transfer.*","events.dropped"]}}`

**Notes** Sent first, on the events connection, before any request. If the events connection
later ends, the acquire fails with `p2p.daemon-unavailable` after saving `driverState`.

### `v1.transfer.list`

**Since** 0.1.0

**Params** `{}`

**Result** Either `{"transfers": [...]}` or a bare array of transfer statuses; anything else
reads as empty, and an item that does not parse is skipped. Fields read
(`src/daemon/types.rs`, `TransferStatus`): `id`, `peer`, `share`, `directory`, `state`,
`bytesTotal`, `bytesDone`, `error` (also parsed: `direction`, `name`, `files`). Negative byte
counts count as 0.

**Errors** A failed call is [`p2p.daemon-unavailable`](errors.md#p2pdaemon-unavailable). Our
transfer missing from the list is [`p2p.transfer-failed`](errors.md#p2ptransfer-failed).

**Events** n/a

**Example** `{"jsonrpc":"2.0","id":2,"method":"v1.transfer.list","params":{}}`

**Notes** Used to attach to a saved `transferId` on resume, every 10 seconds as the source of
truth, and at once after an `events.dropped` event. States read: `completed` (done);
`failed`, `cancelled`, `rejected` (mapped to an error, see [errors.md](errors.md)); `waiting`
(starts the 15 minute peer-offline clock); others count as running.

### `v1.transfer.pull`

**Since** 0.1.0

**Params** `{"peer": <driverState peer>, "share": <driverState share>, "directory":
"<stagingDir>/.lapis-p2p", "autoSources": true}`

**Result** A transfer status as in [`v1.transfer.list`](#v1transferlist); its `id` must not be
empty.

**Errors** A JSON-RPC `error` answer is mapped by its message as a `failed` transfer
(`classify`, see [errors.md](errors.md)); a transport failure is
[`p2p.daemon-unavailable`](errors.md#p2pdaemon-unavailable); an unreadable answer or an empty id
is [`p2p.transfer-failed`](errors.md#p2ptransfer-failed).

**Events** The new `transferId` is saved with a [`driverState`](methods.md#driverstate)
notification.

**Example** `{"jsonrpc":"2.0","id":3,"method":"v1.transfer.pull","params":{"peer":"<device id>","share":"t-...","directory":"/games/.staging/7f9c/.lapis-p2p","autoSources":true}}`

**Notes** The receive folder is created first (failure: [`p2p.disk`](errors.md#p2pdisk)). At
most 3 pulls per acquire (the first plus re-pulls after an ID clash).

### `v1.transfer.cancel`

**Since** 0.1.0

**Params** `{"id": <transfer id>}`

**Result** Ignored; so is a failure.

**Errors** n/a (best effort).

**Events** Followed by a `driverState` notification with `transferId` `null`.

**Example** `{"jsonrpc":"2.0","id":7,"method":"v1.transfer.cancel","params":{"id":"<transfer id>"}}`

**Notes** Sent on the host's `cancel` (answer `p2p.cancelled`), after 15 minutes `waiting`
(answer `p2p.peer-offline`), and for a transfer killed by an ID clash before pulling again.

### `v1.event`

**Since** 0.1.0

**Params** A notification from the daemon: `{"jsonrpc":"2.0","method":"v1.event","params":
{"type": string, "data": object}}` (`src/daemon/types.rs`, `Event::from_message`). Only events
whose `data.id` is this transfer's id are used.

**Result** n/a (a notification, daemon to sidecar).

**Errors** `transfer.failed` is mapped by `data.state` and `data.reason` (see
[errors.md](errors.md)).

**Events** Types read:
`transfer.accepted` and `transfer.progress` (`id`, `bytesTotal`, `bytesDone`: become
[`progress`](methods.md#progress)); `transfer.completed` (`id`: finalize starts);
`transfer.failed` (`id`, `state`, `reason`); `transfer.source` (`id`, `deviceId`, `state`,
`reason`: becomes a [`log`](methods.md#log) line); `events.dropped` (polls
[`v1.transfer.list`](#v1transferlist) at once). Other types are ignored.

**Example** `{"jsonrpc":"2.0","method":"v1.event","params":{"type":"transfer.progress","data":{"id":"<transfer id>","bytesTotal":2097152,"bytesDone":1048576}}}`

**Notes** The daemon may send more members (the daemon docs name `seq` and `time`); unknown
members are ignored.
