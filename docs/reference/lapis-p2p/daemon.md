# `lapis-p2p` daemon control API, as this crate uses it

The daemon is [lapis-p2p v0.1.0](https://github.com/omgitsyasir/lapis-p2p/tree/v0.1.0), a
separate, read-only repo that owns its API docs (control socket:
[docs/embedding.md, "Control socket"](https://github.com/omgitsyasir/lapis-p2p/blob/v0.1.0/docs/embedding.md#control-socket-any-language)).
This page lists only what `lapis-p2p-acquire` (`src/daemon/`, `src/session/`) and the
device-group library ([group.md](group.md), `src/group/`, wrappers in `src/daemon/api.rs` and
`src/daemon/api_transfer.rs`) send and read; other daemon methods and fields are out of scope.
The daemon decodes params strictly, so the group wrappers omit absent optional members instead
of sending `null`.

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
the one `daemon.json` names. Device group: `daemon::events::open` sends it on the request connection after subscribing and requires `deviceId` to equal `daemon.json`'s; otherwise every failure is `RpcError::Unavailable`.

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
later ends, the acquire fails with `p2p.daemon-unavailable` after saving `driverState`. Device group: `daemon::events::open` subscribes with `{"types":["peer.*","pair.*","transfer.*","events.dropped"]}` (`group::EVENT_TYPES`) and delivers events as `DaemonInput::Event`, then `DaemonInput::Lost` when the connection ends ([`group.daemon-unavailable`](group.md#groupdaemon-unavailable)).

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
(starts the 15 minute peer-offline clock); others count as running. Device group: `transfer_list` accepts either shape; it is called once per `events.dropped` and once on `open` (when hints are in flight) to settle pending pulls and in-flight hints whose end was missed, and in events-only mode to learn the receive folder (`directory`) of incoming hints.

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
most 3 pulls per acquire (the first plus re-pulls after an ID clash). Device group: `transfer_pull_file` sends `{"peer","share":"lapis-sync/<path>","directory":<abs>}` plus `"autoSources":true` only for blobs; the share path is checked first (label, `/`, relative path without `..`, `\`, `:` or an empty segment). A later `transfer.failed` with reason "share not available" means the peer does not have the file.

### `v1.transfer.cancel`

**Since** 0.1.0

**Params** `{"id": <transfer id>}`

**Result** Ignored; so is a failure.

**Errors** n/a (best effort).

**Events** Followed by a `driverState` notification with `transferId` `null`.

**Example** `{"jsonrpc":"2.0","id":7,"method":"v1.transfer.cancel","params":{"id":"<transfer id>"}}`

**Notes** Sent on the host's `cancel` (answer `p2p.cancelled`), after 15 minutes `waiting`
(answer `p2p.peer-offline`), and for a transfer killed by an ID clash before pulling again. Device group: sent for pulls with no start or progress for 120 s, for pulls a previous process left (on `open`), and for a removed device's pulls; failures are ignored.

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
members are ignored. Device group: reads `peer.connected`/`peer.disconnected` (`deviceId`), `pair.succeeded`/`pair.failed` (`sessionId`, `deviceId`, `name`, `reason`, `final`), `transfer.accepted`/`transfer.progress` (`id`), `transfer.completed` (`id`, `direction`, `deviceId`, `name`), `transfer.failed` (`id`, `state`, `reason`) and `events.dropped`.

## Device group calls

Sent only by the device-group library ([group.md](group.md)). Errors map to `group.*` codes:
unavailable or `-32003` is [`group.daemon-unavailable`](group.md#groupdaemon-unavailable),
`-32004` or `-32002` is [`group.pair-failed`](group.md#grouppair-failed), and anything else
(including an unreadable answer, `-32603`) is [`group.daemon-error`](group.md#groupdaemon-error).

### `v1.peers.list`

**Since** Unreleased (P5-ext-02a library)

**Params** `{}`

**Result** A bare array (or `{"peers":[...]}`) of `peers.Status`; fields read: `deviceId`,
`name`, `role`, `state`, `transport` (`src/daemon/types.rs`, `PeerStatus`). A peer is online
when `state` is `connected-lan`, `connected-wan` or `relayed`.

**Errors** See the section intro.

**Events** n/a

**Example** `{"jsonrpc":"2.0","id":4,"method":"v1.peers.list","params":{}}`

**Notes** Called once per `pass`, `status` and blob lookup to learn who is online.

### `v1.peers.remove`

**Since** Unreleased (P5-ext-02a library)

**Params** `{"deviceId": <id>}`

**Result** Ignored.

**Errors** See the section intro.

**Events** n/a

**Example** `{"jsonrpc":"2.0","id":5,"method":"v1.peers.remove","params":{"deviceId":"DEVB-BBBB"}}`

**Notes** Sent by `remove_device` after its pulls are cancelled.

### `v1.peer.role`

**Since** Unreleased (P5-ext-02a library)

**Params** `{"peer": <id>, "role": "full"}` (the wrapper also knows `restricted` and `admin`).

**Result** `peers.Status` as in [`v1.peers.list`](#v1peerslist).

**Errors** See the section intro; an unknown peer is a `group.daemon-error`.

**Events** n/a

**Example** `{"jsonrpc":"2.0","id":6,"method":"v1.peer.role","params":{"peer":"DEVA-AAAA","role":"full"}}`

**Notes** Pairing leaves new peers `restricted`; each side promotes the other (`accept_invite`,
`promote`, and `pair.succeeded` for the inviter).

### `v1.peer.set`

**Since** Unreleased (P5-ext-02a library)

**Params** `{"peer": <id>, "name": <name>}`; no other member is sent.

**Result** `peers.Status`.

**Errors** See the section intro.

**Events** n/a

**Example** `{"jsonrpc":"2.0","id":7,"method":"v1.peer.set","params":{"peer":"DEVB-BBBB","name":"Laptop"}}`

**Notes** Only when `promote` or `pair.succeeded` has a non-empty name.

### `v1.config.get`

**Since** Unreleased (P5-ext-02a library)

**Params** `{"path": <path>}` or `{}` for the whole config. Paths used: `shares`,
`transfer.directory` and the pointer `/extensions/dev.lapis.sync` (a key with dots needs the
RFC 6901 form).

**Result** The value at the path.

**Errors** `-32602` with "config path not found" means absent (an empty member list, or no
receive folder); other errors as in the section intro.

**Events** n/a

**Example** `{"jsonrpc":"2.0","id":8,"method":"v1.config.get","params":{"path":"/extensions/dev.lapis.sync"}}`

**Notes** Read on `open` and after every member-list write to verify it.

### `v1.config.set`

**Since** Unreleased (P5-ext-02a library)

**Params** `{"path": "shares.-", "value": {"name":"lapis-sync","path":<abs>,"allow":[]}}` to
add the share, or `{"path": "/extensions/dev.lapis.sync", "value": {"v":1,"members":[...]}}`.

**Result** Ignored.

**Errors** A `-32602` when adding the share is re-read once (a concurrent writer); see also
[`group.config`](group.md#groupconfig).

**Events** n/a

**Example** `{"jsonrpc":"2.0","id":9,"method":"v1.config.set","params":{"path":"shares.-","value":{"name":"lapis-sync","path":"/data/group/share","allow":[]}}}`

**Notes** No compare-and-swap; `config.replace` is never used.

### `v1.config.unset`

**Since** Unreleased (P5-ext-02a library)

**Params** `{"path": <path>}`

**Result** Ignored.

**Errors** See the section intro.

**Events** n/a

**Example** `{"jsonrpc":"2.0","id":10,"method":"v1.config.unset","params":{"path":"/extensions/dev.lapis.sync"}}`

**Notes** A wrapper only (`src/daemon/api.rs`); the store does not call it in 02a.

### `v1.pair.start`

**Since** Unreleased (P5-ext-02a library)

**Params** `{"mode": "invite"}` plus `"ttlSeconds"` (0 to 604800) only when given.

**Result** `pairing.Info`; fields read: `sessionId`, `mode`, `code`, `uri`, `expiresAt`.

**Errors** `-32003` (no network or addresses) is `group.daemon-unavailable`.

**Events** Later `pair.succeeded` / `pair.failed` with this `sessionId` (see [`v1.event`](#v1event)).

**Example** `{"jsonrpc":"2.0","id":11,"method":"v1.pair.start","params":{"mode":"invite","ttlSeconds":600}}`

**Notes** The session id is kept in memory only, like the daemon's session.

### `v1.pair.accept`

**Since** Unreleased (P5-ext-02a library)

**Params** `{"code": <invite URI or code>}` plus `"name"` only when given.

**Result** `peers.Status` of the inviting device.

**Errors** `-32004` (wrong or unknown code) and `-32002` (already paired) are
[`group.pair-failed`](group.md#grouppair-failed).

**Events** `pair.succeeded` on both devices.

**Example** `{"jsonrpc":"2.0","id":12,"method":"v1.pair.accept","params":{"code":"lapis://pair?..."}}`

**Notes** Followed by `v1.peer.role {role:"full"}` and a member-list write.

### `v1.pair.cancel`

**Since** Unreleased (P5-ext-02a library)

**Params** `{"sessionId": <id>}`

**Result** Ignored.

**Errors** See the section intro.

**Events** n/a

**Example** `{"jsonrpc":"2.0","id":13,"method":"v1.pair.cancel","params":{"sessionId":"<id>"}}`

**Notes** Sent by `cancel_invite`.

### `v1.transfer.send`

**Since** Unreleased (P5-ext-02a library)

**Params** `{"peer": <member id>, "path": "<dataDir>/group/hints/<peer>/lapis-sync-<selfId>-<seq>.json"}`

**Result** `transfer.Status`; its `id` tracks the in-flight hint.

**Errors** A failure is noted for `status` and the hint is retried on a later pass.

**Events** An outgoing `transfer.completed` sets `deliveredSeq`; `transfer.failed` clears the
in-flight hint. The receiver sees an incoming `transfer.completed` with the hint's name.

**Example** `{"jsonrpc":"2.0","id":14,"method":"v1.transfer.send","params":{"peer":"DEVB-BBBB","path":"/data/group/hints/DEVB-BBBB/lapis-sync-DEVA-AAAA-3.json"}}`

**Notes** Auto-accepted on the receiver because members are `full`; it lands in the
receiver's `transfer.directory` (see [group.md](group.md#head-discovery)).
