# `lapis-p2p-sync` methods and notifications

The sidecar `lapis-p2p-sync` speaks the Remote protocol v1 of lapis-core `v0.1.0-beta.10`:
[lapis-sync.md section 6][sync] and the [long-lived sidecar][sidecar] rules. `METHODS` and
`NOTIFICATIONS_IN` are in `src/wire.rs`; params are decoded in `src/wire/setup.rs` and
`src/wire/sync.rs` into the typed `Request` of `src/backend.rs`, which `P2pBackend`
(`src/backend_p2p.rs`) runs on `lapis_p2p::group::GroupRemote` (see
[group.md](../lapis-p2p/group.md#remote-adapter-groupremote)).

Framing: one JSON object per line on stdin and stdout, handled on one thread in arrival order;
a `getBlob` that waits for a member is parked and answered later. Incoming lines over 64 MiB,
lines that are not a JSON-RPC object, batch arrays and messages without `method` are skipped
with one stderr line and no answer. Outgoing lines stay under 8 MiB (a larger answer becomes
[`remote.failed`](errors.md#remotefailed); a larger notification is dropped with a stderr line). Unknown params
are ignored; params that cannot be decoded answer [`-32602`](errors.md#-32602). Every other error is
[`-32000`](errors.md#-32000) with `data.code` and `data.retryable`. Any call before
`initialize` fails with [`remote.bad-request`](errors.md#remotebad-request). One instance at most (`maxInstances` 1, enforced by core);
a call naming another `remoteId` fails with [`remote.unknown-instance`](errors.md#remoteunknown-instance).

## Methods this remote does not have

`authorize`, `unlock`, `lock` and `compact` answer [`-32601`](errors.md#-32601) with the
request id, like every other unknown name: a device group has no account to sign in to and no
passphrase (the daemon's pairing is its trust). Core's fixtures for them are checked for
envelope shape only (`tests/conformance.rs`, tests named `*_shape_*`).

## Methods

### `initialize`

**Since** 0.1.0-beta.1

**Params** `{protocolVersion: 1, kind: "Remote", deviceId, engineVersion, remoteIds, hostParams}`. `deviceId` (the engine device id, a lowercase UUID; anything else is kept as none) is written into this device's group head as `engineDeviceId`. `remoteIds` lists the instances the engine still has: a bound instance not listed is forgotten locally (as [`forget`](#forget)). `hostParams` is accepted and never read, stored or logged.

**Result** `{"protocolVersion": 1}` whatever the host sent; the host checks it (fixture `initialize/protocol-mismatch.json`, checked as a shape test).

**Errors** [`-32602`](errors.md#-32602) for undecodable params.

**Events** Starts `tick`: background passes and the notifications below.

**Example** `{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":1,"kind":"Remote","deviceId":"9e2a0000-0000-4000-8000-000000000001","engineVersion":"0.1.0-beta.9","remoteIds":["3c1d0000-0000-4000-8000-000000000001"],"hostParams":{}}}` answers `{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}`.

**Notes** The daemon is opened at the first `configure` (or on the next tick when the bound instance is known from `instance.json`). When it forgets the bound instance (not in `remoteIds`), each parked [`getBlob`](#getblob) is answered [`remote.unknown-instance`](errors.md#remoteunknown-instance) after the initialize result (since 0.1.0-beta.2).

### `configure`

**Since** 0.1.0-beta.1

**Params** `{remoteId, config, secrets, ...}`. Only `remoteId` is read: the instance schema is empty and host-param members are ignored.

**Result** `{}`. Binds `remoteId` (saved in `<dataDir>/instance.json`) and tries to open the daemon. An unset or unreachable daemon is a [`status`](#status), not a configure failure. Always `{}` for decodable params: when `instance.json` cannot be written the id is still bound for this run, a [`log`](#log) line says why, and `status` is `error` with `remote.failed` and the reason until a later `configure` saves it (since 0.1.0-beta.2; lapis-sync.md 6.4 allows configure to fail only with `remote.invalid-config`).

**Errors** [`-32602`](errors.md#-32602) for undecodable params.

**Events** [`statusChanged`](#statuschanged) on the next tick.

**Example** `{"jsonrpc":"2.0","id":2,"method":"configure","params":{"remoteId":"3c1d0000-0000-4000-8000-000000000001","config":{},"secrets":{}}}` answers `{"jsonrpc":"2.0","id":2,"result":{}}`.

**Notes** Core enforces `maxInstances` 1, so a second id never arrives from a conforming host; if it does, the last configured id wins. The sidecar never pairs, sets roles or edits the daemon config here.

### `forget`

**Since** 0.1.0-beta.1

**Params** `{remoteId}`.

**Result** `{}`, also for an unknown id. Each parked `getBlob` is answered with [`remote.unknown-instance`](errors.md#remoteunknown-instance) before forget's own `{}` (since 0.1.0-beta.2; before, it was dropped unanswered).

**Errors** [`-32602`](errors.md#-32602) for undecodable params.

**Events** n/a

**Example** `{"jsonrpc":"2.0","id":2,"method":"forget","params":{"remoteId":"3c1d0000-0000-4000-8000-000000000001"}}` answers `{"jsonrpc":"2.0","id":2,"result":{}}`.

**Notes** Local state only: cancels pulls in flight and parked `getBlob`s, deletes `peers/`, `blob-incoming/`, `hints/`, the hint state of `outbox.json` and `instance.json`. It keeps `share/` and the rest of `outbox.json` (seqs stay monotonic) and the share registration; it never unpairs or changes a role. Works without a daemon.

### `test`

**Since** 0.1.0-beta.1

**Params** `{remoteId}`.

**Result** `{ok: true}` when the daemon answers (members may be offline); `{ok: false, message}` when it is not configured or cannot be reached.

**Errors** [`remote.unknown-instance`](errors.md#remoteunknown-instance); [`-32602`](errors.md#-32602).

**Events** n/a

**Example** `{"jsonrpc":"2.0","id":3,"method":"test","params":{"remoteId":"3c1d0000-0000-4000-8000-000000000001"}}` answers `{"jsonrpc":"2.0","id":3,"result":{"ok":false,"message":"daemon.controlAddress is not set; the launcher sets it"}}`.

**Notes** Opens the daemon now when it is not open (ignoring the reconnect backoff).

### `status`

**Since** 0.1.0-beta.1

**Params** `{remoteId}`.

**Result** `{state, code?, action?, message?, detail?}` (lapis-sync.md 6.4): `ok`; `degraded` with "N of M devices are offline or not answering" when a member is offline or stuck; `offline` with `code` `remote.offline` when the daemon cannot be reached; `error` with `code` `remote.daemon-not-configured` and `action` `editConfig` when `daemon.controlAddress` is not set; `error` with `code` `remote.failed` for a store failure, and first of all while `instance.json` could not be written (since 0.1.0-beta.2; the message says why). `detail` (when there are members) is `{members: [{deviceId, name, role, online, state, engineDeviceId?, lastPullAt?}], truncated?}`: at most 64 members, names cut to 64 bytes, at most 16 KiB. `state` is `ok`, `behind`, `offline` or `stuck`; `lastPullAt` is RFC 3339 UTC (`2026-12-16T12:00:00Z`). `usedBytes` and `quotaBytes` are never sent.

**Errors** [`remote.unknown-instance`](errors.md#remoteunknown-instance); [`-32602`](errors.md#-32602).

**Events** n/a

**Example** `{"jsonrpc":"2.0","id":4,"method":"status","params":{"remoteId":"3c1d0000-0000-4000-8000-000000000001"}}` answers `{"jsonrpc":"2.0","id":4,"result":{"state":"degraded","message":"1 of 2 devices are offline or not answering","detail":{"members":[{"deviceId":"<daemon device id>","name":"Laptop","role":"full","online":false,"state":"offline","engineDeviceId":"9e2a0000-0000-4000-8000-000000000002","lastPullAt":"2026-12-16T12:00:00Z"}]}}}`.

**Notes** Never fails for the bound instance. The full member list is [`x.members`](#xmembers).

### `pushOps`

**Since** 0.1.0-beta.1

**Params** `{remoteId, batchId, ops}`: `batchId` a lowercase UUID, `ops` a JSON array (its text is stored unchanged, at most 6 MiB).

**Result** `{accepted: n}` (`n` = the array length; `0` for an empty array, which writes nothing). A repeated `batchId` answers the same count without a new seq.

**Errors** [`remote.bad-request`](errors.md#remotebad-request) (bad `batchId`, batch over 6 MiB), [`-32602`](errors.md#-32602) (`ops` not an array), [`remote.unknown-instance`](errors.md#remoteunknown-instance); [`remote.daemon-not-configured`](errors.md#remotedaemon-not-configured) while `daemon.controlAddress` is not set; [`remote.offline`](errors.md#remoteoffline) (retryable) while the daemon cannot be reached, [`remote.io`](errors.md#remoteio), [`remote.failed`](errors.md#remotefailed).

**Events** Members fetch the batch on their next pass and send `remoteChanged` there.

**Example** `{"jsonrpc":"2.0","id":4,"method":"pushOps","params":{"remoteId":"3c1d0000-0000-4000-8000-000000000001","batchId":"7f9c0000-0000-4000-8000-000000000001","ops":[{"opId":"..."},{"opId":"..."}]}}` answers `{"jsonrpc":"2.0","id":4,"result":{"accepted":2}}`.

**Notes** Published to this device's share (`share/ops/<seq>-<batchId>.json`, see [group.md](../lapis-p2p/group.md)).

### `pullOps`

**Since** 0.1.0-beta.1

**Params** `{remoteId, cursor, limit}`: `cursor` `null` (or absent) for the beginning, else a cursor this sidecar returned; `limit` the most ops (at least one whole batch is taken).

**Result** `{ops, cursor, more}`. Runs one pass, then takes members' batches in order while the page stays within `limit` ops and 6 MiB; `more` when a batch did not fit (it is not consumed). Ops are sent as their stored text. A stored batch that is not a JSON array or is over 7 MiB is skipped and logged ([`log`](#log)).

**Errors** [`remote.cursor-expired`](errors.md#remotecursor-expired) for `""` or a cursor that does not decode (pull again from `null`); [`remote.unknown-instance`](errors.md#remoteunknown-instance); [`remote.daemon-not-configured`](errors.md#remotedaemon-not-configured) while `daemon.controlAddress` is not set; [`remote.offline`](errors.md#remoteoffline) (retryable) while the daemon cannot be reached.

**Events** n/a

**Example** `{"jsonrpc":"2.0","id":5,"method":"pullOps","params":{"remoteId":"3c1d0000-0000-4000-8000-000000000001","cursor":null,"limit":2000}}` answers `{"jsonrpc":"2.0","id":5,"result":{"ops":[...],"cursor":"<opaque>","more":false}}`.

**Notes** The cursor holds the fetched seq per member; entries of a member that left are kept unchanged (the cursor never drops an entry).

### `hasBlobs`

**Since** 0.1.0-beta.1

**Params** `{remoteId, hashes}`: at most 1000 BLAKE3 hex hashes.

**Result** `{present}`: the asked hashes this device or a member holds (by the blob indexes read so far), in input order without duplicates.

**Errors** [`remote.bad-request`](errors.md#remotebad-request) (over 1000), [`remote.unknown-instance`](errors.md#remoteunknown-instance); [`remote.daemon-not-configured`](errors.md#remotedaemon-not-configured) while `daemon.controlAddress` is not set; [`remote.offline`](errors.md#remoteoffline) (retryable) while the daemon cannot be reached.

**Events** n/a

**Example** `{"jsonrpc":"2.0","id":7,"method":"hasBlobs","params":{"remoteId":"3c1d0000-0000-4000-8000-000000000001","hashes":["aaaa..."]}}` answers `{"jsonrpc":"2.0","id":7,"result":{"present":["aaaa..."]}}`.

**Notes** A member's blob counts once its index lists it, before the bytes are here.

### `putBlob`

**Since** 0.1.0-beta.1

**Params** `{remoteId, hash, sizeBytes, path}`: `path` absolute (only read).

**Result** `{}` once the blob is in this device's share.

**Errors** [`remote.bad-request`](errors.md#remotebad-request) (relative path, size differs), [`remote.too-large`](errors.md#remotetoo-large) (over 256 MiB), [`remote.integrity`](errors.md#remoteintegrity) (hash differs), [`remote.io`](errors.md#remoteio), [`remote.unknown-instance`](errors.md#remoteunknown-instance); [`remote.daemon-not-configured`](errors.md#remotedaemon-not-configured) while `daemon.controlAddress` is not set; [`remote.offline`](errors.md#remoteoffline) (retryable) while the daemon cannot be reached.

**Events** [`progress`](#progress) `0` before and `sizeBytes` after.

**Example** `{"jsonrpc":"2.0","id":8,"method":"putBlob","params":{"remoteId":"3c1d0000-0000-4000-8000-000000000001","hash":"bbbb...","sizeBytes":4096,"path":"/data/.../up/bbbb..."}}` answers `{"jsonrpc":"2.0","id":8,"result":{}}`.

**Notes** Idempotent by hash.

### `getBlob`

**Since** 0.1.0-beta.1

**Params** `{remoteId, hash, path}`: `path` absolute and not existing yet.

**Result** `{sizeBytes}` once the file is at `path`. A blob held here is copied at once; otherwise the request is parked and answered after a member delivers it (passes every second while parked), within 10 minutes.

**Errors** [`remote.blob-unavailable`](errors.md#remoteblob-unavailable) (retryable: every holder offline, a copy failed its hash, or not delivered in 10 minutes); [`remote.blob-not-found`](errors.md#remoteblob-not-found) (no member lists it and every member is online with its blob index fully read); [`remote.unknown-instance`](errors.md#remoteunknown-instance); [`remote.daemon-not-configured`](errors.md#remotedaemon-not-configured) while `daemon.controlAddress` is not set; [`remote.offline`](errors.md#remoteoffline) (retryable) while the daemon cannot be reached.

**Events** [`progress`](#progress) with `bytesDone` = `bytesTotal` = the size, just before the result.

**Example** `{"jsonrpc":"2.0","id":9,"method":"getBlob","params":{"remoteId":"3c1d0000-0000-4000-8000-000000000001","hash":"aaaa...","path":"/data/.../down/aaaa..."}}` answers `{"jsonrpc":"2.0","method":"progress","params":{"requestId":9,"bytesDone":512,"bytesTotal":512}}` then `{"jsonrpc":"2.0","id":9,"result":{"sizeBytes":512}}`.

**Notes** A cancelled request ([`$/cancel`](#cancel)) is dropped: no answer, and `path` is never written. A parked request is answered [`remote.unknown-instance`](errors.md#remoteunknown-instance) by [`forget`](#forget); on [`shutdown`](#shutdown) it is dropped unanswered (core fails calls still pending when it stops the process).

### `x.members`

**Since** 0.1.0-beta.1

**Params** `{remoteId?}`: when given, it must be the bound instance.

**Result** `{members: [{deviceId, name, role, online, state, engineDeviceId?, lastPullAt?, headSeq, fetchedSeq, pendingPulls}]}`: every member, uncut; `[]` while the daemon is not open.

**Errors** [`remote.unknown-instance`](errors.md#remoteunknown-instance); [`-32602`](errors.md#-32602).

**Events** n/a

**Example** `{"jsonrpc":"2.0","id":10,"method":"x.members","params":{"remoteId":"3c1d0000-0000-4000-8000-000000000001"}}` answers `{"jsonrpc":"2.0","id":10,"result":{"members":[]}}`.

**Notes** An `x.` extension method (lapis-sync.md 6): core never sends it; a host may, for a device list.

## Notifications from the engine

### `$/cancel`

**Since** 0.1.0-beta.1

**Params** `{id}`: a request id.

**Result** n/a (notification).

**Errors** n/a; an unknown id is ignored.

**Events** n/a

**Example** `{"jsonrpc":"2.0","method":"$/cancel","params":{"id":9}}`

**Notes** A parked `getBlob` is dropped and never answered; other requests are already answered (they run to completion in order).

### `shutdown`

**Since** 0.1.0-beta.1

**Params** none.

**Result** n/a (notification).

**Errors** n/a

**Events** n/a

**Example** `{"jsonrpc":"2.0","method":"shutdown"}`

**Notes** Closes the daemon connection and exits 0 with nothing more on stdout. The end of stdin does the same. A parked `getBlob` is not answered: lapis-sync.md 6.3 asks only for an exit within 10 s, and core fails its pending calls itself.

### `hostParamsChanged`

**Since** 0.1.0-beta.1

**Params** `{hostParams}`.

**Result** n/a (notification).

**Errors** n/a

**Events** n/a

**Example** `{"jsonrpc":"2.0","method":"hostParamsChanged","params":{"hostParams":{}}}`

**Notes** Ignored (no output): this remote uses no host params. The `configure` calls that follow it are answered as usual.

## Notifications to the engine

### `remoteChanged`

**Since** 0.1.0-beta.1

**Params** `{remoteId}`.

**Result** n/a (notification).

**Errors** n/a

**Events** n/a

**Example** `{"jsonrpc":"2.0","method":"remoteChanged","params":{"remoteId":"3c1d0000-0000-4000-8000-000000000001"}}`

**Notes** After a background pass admitted members' ops, at most every 2 s (the last one always sent). The engine pulls.

### `statusChanged`

**Since** 0.1.0-beta.1

**Params** `{remoteId, state, code?, action?, message?, detail?}`: the [`status`](#status) result.

**Result** n/a (notification).

**Errors** n/a

**Events** n/a

**Example** `{"jsonrpc":"2.0","method":"statusChanged","params":{"remoteId":"3c1d0000-0000-4000-8000-000000000001","state":"offline","code":"remote.offline","message":"cannot connect to the lapis-p2p daemon: ..."}}`

**Notes** When the state or a member's state changes, at most every 5 s (the last change always sent); once after `configure`.

### `progress`

**Since** 0.1.0-beta.1

**Params** `{requestId, bytesDone, bytesTotal?}`.

**Result** n/a (notification).

**Errors** n/a

**Events** n/a

**Example** `{"jsonrpc":"2.0","method":"progress","params":{"requestId":8,"bytesDone":4096,"bytesTotal":4096}}`

**Notes** Only for `putBlob` and `getBlob`, and never for a cancelled request.

### `log`

**Since** 0.1.0-beta.1

**Params** `{line}`.

**Result** n/a (notification).

**Errors** n/a

**Events** n/a

**Example** `{"jsonrpc":"2.0","method":"log","params":{"line":"skipped op batch 3 of <device>: not a JSON array"}}`

**Notes** New store notes and skipped batches, at most one per second (16 queued). Never params, op text or host params.

[sync]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.10/protocol/v1/lapis-sync.md#6-remote-sidecar-protocol-p4-core-06
[sidecar]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.10/protocol/v1/lapis-extension-sidecar.md#long-lived-sidecars-remote
