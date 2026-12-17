# `lapis-p2p` methods and notifications

`METHODS` in `src/wire.rs` holds `acquire` only. The flow is
[DESIGN.md section 7](../../../extensions/lapis-p2p/DESIGN.md#7-the-acquire-flow-lapis-p2p-acquire);
the framing is the [sidecar protocol][sidecar].

### `acquire`

**Since** 0.1.0

**Params** From the [`acquire` params][acquire] the sidecar uses (`src/wire.rs`,
`parse_request`): `protocolVersion` (must be `1`), `stagingDir` (absolute path of an existing
folder), `dataDir` (string; may be empty, then
[`LAPIS_EXTENSION_DATA_DIR`](README.md#lapis_extension_data_dir) is used) and `driverState`
(string or `null`; see [`driverState`](#driverstate)). The other protocol params (`capability`,
`jobId`, `canonicalId`, `title`, `attempt`) are ignored.

**Result** `{"expectedTreeHash": <driverState treeHash>, "content": {"actions": [...],
"version"?: {...}}}`. `expectedTreeHash` is the [lapis-tree-v1][tree] root the staged files must
have. `actions` are the offer's actions after validation (members `name`, `executable`,
`arguments`, `workingDir`, `isPrimary`, `os`, `id`, `kind`, `arch`; every `executable` checked
to be a regular file, not a link, in the moved tree); `version` is sent only when the offer's
`version` is an object.

**Errors** All are [`-32000`](errors.md#-32000):
[`p2p.bad-request`](errors.md#p2pbad-request), [`p2p.no-offer`](errors.md#p2pno-offer),
[`p2p.bad-offer`](errors.md#p2pbad-offer),
[`p2p.daemon-unavailable`](errors.md#p2pdaemon-unavailable),
[`p2p.share-unavailable`](errors.md#p2pshare-unavailable),
[`p2p.source-changed`](errors.md#p2psource-changed),
[`p2p.cancelled-by-peer`](errors.md#p2pcancelled-by-peer), [`p2p.disk`](errors.md#p2pdisk),
[`p2p.transfer-failed`](errors.md#p2ptransfer-failed),
[`p2p.cancelled`](errors.md#p2pcancelled), [`p2p.peer-offline`](errors.md#p2ppeer-offline),
[`p2p.overlay-present`](errors.md#p2poverlay-present).

**Events** [`progress`](#progress), [`log`](#log), [`driverState`](#driverstate).

**Example**

```text
> {"jsonrpc":"2.0","id":1,"method":"acquire","params":{"protocolVersion":1,"capability":"acquisition:p2p","stagingDir":"/games/.staging/7f9c","dataDir":"/data/extension-data/lapis-p2p","driverState":"{\"v\":1,\"peer\":\"<device id>\",\"share\":\"t-...\",\"treeHash\":\"tree:blake3:<64 hex>\",\"content\":{\"actions\":[{\"name\":\"Play\",\"executable\":\"game.sh\"}]},\"transferId\":null,\"phase\":\"pull\"}"}}
< {"jsonrpc":"2.0","method":"progress","params":{"bytesDone":0}}
< {"jsonrpc":"2.0","method":"driverState","params":{"state":"{...\"transferId\":\"<id>\",\"phase\":\"pull\"}"}}
< {"jsonrpc":"2.0","method":"progress","params":{"bytesDone":1048576,"bytesTotal":2097152,"bytesPerSecond":524288.0}}
< {"jsonrpc":"2.0","method":"driverState","params":{"state":"{...\"phase\":\"finalize\"}"}}
< {"jsonrpc":"2.0","method":"driverState","params":{"state":"{...\"phase\":\"done\"}"}}
< {"jsonrpc":"2.0","id":1,"result":{"expectedTreeHash":"tree:blake3:<64 hex>","content":{"actions":[{"name":"Play","executable":"game.sh"}]}}}
```

**Notes**
- Any other method, a line that is not JSON, `jsonrpc` not `"2.0"` or `id` not `1` is answered
  with `-32000` `p2p.bad-request`, never `-32601`.
- Resume: with a saved `transferId` the sidecar attaches to that transfer if
  `v1.transfer.list` still shows it as ours (same peer, share and receive folder) in state
  `requested`, `offered`, `pending`, `active`, `waiting` or `completed`; otherwise it pulls
  again. Files already received are reused by the daemon.
- With `phase` `finalize` or `done` the daemon is not needed: the sidecar finalizes (or
  re-checks) the staged files and answers.
- Progress is coalesced to at most one line per second for changed values, with a heartbeat at
  least every 15 seconds; `v1.transfer.list` is polled every 10 seconds; a transfer that stays
  `waiting` for 15 minutes is cancelled with `p2p.peer-offline` (`src/clock.rs`, `Timing`).
- A `rejected` transfer whose reason contains "ID in use" (a lapis-p2p v0.1.0 duplicate-pull
  race) is cancelled and pulled again, up to 3 pulls per acquire, with a `log` line.
- `savePaths` and `roms` are never delivered.

### `cancel`

**Since** 0.1.0

**Params** None: `{"jsonrpc":"2.0","method":"cancel"}`, sent by the host on stdin after the
request ([`cancel`][cancel] in the protocol).

**Result** n/a (a notification). The pending `acquire` answers
[`p2p.cancelled`](errors.md#p2pcancelled) (retryable).

**Errors** n/a. Lines on stdin that are not a `cancel` are ignored.

**Events** Before the answer: `driverState` with `transferId` `null` and `phase` `pull`.

**Example**

```text
> {"jsonrpc":"2.0","method":"cancel"}
< {"jsonrpc":"2.0","method":"driverState","params":{"state":"{...\"transferId\":null,\"phase\":\"pull\"}"}}
< {"jsonrpc":"2.0","id":1,"error":{"code":-32000,"message":"the transfer was cancelled","data":{"code":"p2p.cancelled","retryable":true}}}
```

**Notes** Acted on while the transfer runs: the sidecar calls
[`v1.transfer.cancel`](daemon.md#v1transfercancel) for its transfer (the daemon keeps finished
files for a later resume), saves the state and answers. Read by `src/main.rs`, handled in
`src/session/mod.rs`. A `cancel` that arrives while the sidecar finalizes without the daemon
(`phase` `finalize` or `done`) is not acted on; that `acquire` still completes.

### `progress`

**Since** 0.1.0

**Params** `{"bytesDone": u64, "bytesTotal"?: u64, "bytesPerSecond"?: number}` (`src/wire.rs`,
`Out::progress`). `bytesTotal` is sent when the daemon reports a total above 0;
`bytesPerSecond` when a rate can be computed from the last five samples and is finite and not
negative.

**Result** n/a (a notification, sidecar to host).

**Errors** n/a

**Events** n/a

**Example** `{"jsonrpc":"2.0","method":"progress","params":{"bytesDone":1048576,"bytesTotal":2097152,"bytesPerSecond":524288.0}}`

**Notes** The first line (`bytesDone` 0) is sent as soon as the transfer starts. Changed values
are sent at most once a second, and an unchanged line at least every 15 seconds, so the host's
idle timeout never fires during a long quiet stretch. Totals, not increments
([notifications][notifications]).

### `log`

**Since** 0.1.0

**Params** `{"line": string}`, cut to 8 KiB at a character boundary (`src/wire.rs`,
`Out::log`).

**Result** n/a (a notification, sidecar to host).

**Errors** n/a

**Events** n/a

**Example** `{"jsonrpc":"2.0","method":"log","params":{"line":"source <device id>: <state> (<reason>)"}}`

**Notes** Sent for `transfer.source` events of this transfer ("source <device id>: <state>",
with the reason in parentheses when there is one) and when an ID clash makes the sidecar pull
again.

### `driverState`

**Since** 0.1.0

**Params** `{"state": string}`: the whole state as a JSON text, `{"v":1,"peer","share",
"treeHash","content":{"actions","version"},"transferId","phase"}` (`src/state.rs`). The host
hands the latest one back as `params.driverState` on the next attempt.

**Result** n/a (a notification, sidecar to host).

**Errors** On the way in, a missing, oversized (over 64 KiB), unreadable or inconsistent state
is [`p2p.no-offer`](errors.md#p2pno-offer); invalid actions are
[`p2p.bad-offer`](errors.md#p2pbad-offer).

**Events** n/a

**Example** `{"jsonrpc":"2.0","method":"driverState","params":{"state":"{\"v\":1,\"peer\":\"<device id>\",\"share\":\"t-...\",\"treeHash\":\"tree:blake3:<64 hex>\",\"content\":{\"actions\":[],\"version\":null},\"transferId\":\"<id>\",\"phase\":\"pull\"}"}}`

**Notes** Sent after a pull starts (new `transferId`), when a clashed transfer is dropped, when
the daemon is lost, on cancel or peer-offline (`transferId` `null`, `phase` `pull`), and when
`phase` becomes `finalize` and then `done`. `peer` is 1 to 128 ASCII letters, digits or `-`;
`share` must be the game share name derived from `treeHash` (`src/share.rs`).

[sidecar]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.11/protocol/v1/lapis-extension-sidecar.md
[acquire]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.11/protocol/v1/lapis-extension-sidecar.md#acquire-host-to-sidecar
[notifications]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.11/protocol/v1/lapis-extension-sidecar.md#notifications-sidecar-to-host
[cancel]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.11/protocol/v1/lapis-extension-sidecar.md#cancel-host-to-sidecar
[tree]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.11/protocol/v1/lapis-tree-v1.md
