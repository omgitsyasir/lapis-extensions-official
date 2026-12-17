# `lapis-p2p-sync`

The device-group Remote of Lapis sync: kind `Remote`, capability `remote:p2p-group`, package
`lapis-p2p-sync` (separate from the `lapis-p2p` acquisition package), version 0.1.1-beta.1.
One long-lived sidecar keeps the op log and blobs in step across the user's own devices
through the lapis-p2p daemon the launcher supervises. The group itself (share layout, heads,
pull engine) is the library `lapis_p2p::group` documented in
[group.md](../lapis-p2p/group.md); its adapter `GroupRemote` is in
[group.md](../lapis-p2p/group.md#remote-adapter-groupremote).

- [methods.md](methods.md): the wire (methods and notifications both ways).
- [errors.md](errors.md): `remote.*` codes and how `group.*` codes map to them.
- [manifest.md](manifest.md): manifest fields and the extension config.

## Status and scope

- Speaks the Remote protocol v1 of lapis-core `v0.1.0-beta.11` ([lapis-sync.md section
  6][sync], [long-lived sidecars][sidecar]). Core's sidecar fixtures are vendored in
  `fixtures/core/sidecar/` and replayed by `tests/conformance.rs` and
  `tests/conformance_sync.rs` (methods it does not have, `authorize`, `unlock`, `lock`, as
  shape checks).
- Members are the daemon's peers with role `full` or `admin` (`v1.peers.list`). The launcher
  pairs devices and sets roles (`v1.peer.role {peer, role}`, `full` on both sides); this
  sidecar never pairs, sets roles, unpairs or relays.
- One instance (`maxInstances` 1).

## Trust boundary

Only the daemon's `full` and `admin` peers may read the sync data. The sidecar keeps the
`lapis-sync` share closed (`allow` empty, `allowAllTrusted` off): it checks when it opens the
daemon, before every pass and before publishing, repairs an open share, and publishes, sends
and pulls nothing when the repair fails
([Share registration](../lapis-p2p/group.md#share-registration)). The daemon serves the share
itself, so a change made between two checks is served until the next one. The host must never
add peers to the `allow` list of `lapis-sync`.

No other share may open the same folder: if an open share of another name covers the
`lapis-sync` folder or lies inside it, the sidecar fails with `group.config`, names that share
and leaves it unchanged. What is already in the folder stays readable through that share until
the host closes or moves it.

The manifest declares `remote.encryption` `endToEnd` ([manifest.md](manifest.md#the-remote-section)),
so core also pushes the private datasets (`identity` in core 0.1.0-beta.11) to this remote.
Every `full` or `admin` peer receives them: the host must give these roles only to the user's
own devices. Friends stay `restricted`, and a `restricted` peer cannot read the sync data. On
each device the data is stored as plaintext.

### Security fix in 0.1.1-beta.1

0.1.0-beta.1 and 0.1.0-beta.2 accepted an existing `lapis-sync` share when only its path
matched. A `restricted` peer could pull the sync data if that share had it in `allow` or had
`allowAllTrusted` set; the sidecar itself set neither, so something else had to. 0.1.1-beta.1
closes such a share the first time it opens the daemon.

## Process and environment

One process per extension, started by the engine with a cleared environment; it serves
stdin and stdout until `shutdown` or the end of stdin, then exits 0. Diagnostics go to stderr
(never params, op text or host params).

### `LAPIS_EXTENSION_DATA_DIR`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** Not set or not absolute: one stderr line and exit 1.

**Events** n/a

**Example** `LAPIS_EXTENSION_DATA_DIR=C:\Users\me\AppData\Roaming\Lapis\extension-data\lapis-p2p-sync`

**Notes** The data folder: `instance.json` and one group folder per daemon identity (see
[Data folder](#data-folder)).

### `LAPIS_EXTENSION_CONFIG`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** Not set, missing, over 64 KiB, not JSON, or without a valid
`daemon.controlAddress`: the sidecar runs not configured
([`remote.daemon-not-configured`](errors.md#remotedaemon-not-configured)).

**Events** n/a

**Example** `LAPIS_EXTENSION_CONFIG=<dataDir>/.lapis/extension-config.json`

**Notes** Read once at start; see [Config](#config).

### `LAPIS_EXTENSION_KIND`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** n/a: anything but `Remote` (or unset) only writes one stderr line; the Remote
protocol is served anyway.

**Events** n/a

**Example** `LAPIS_EXTENSION_KIND=Remote`

**Notes** Set by core v0.1.0-beta.9 for long-lived sidecars.

## Config

One setting, [`daemon`](manifest.md#daemon) `{controlAddress}`: the lapis-p2p daemon's control
address from its `daemon.json` (named pipe on Windows, socket path on Unix). The launcher
sets it with `set_extension_config` once its daemon runs; core restarts a running sidecar on
any change of the extension config (`shutdown`, then `initialize` and every `configure`;
lapis-sync.md 6.2), so a changed address applies at once. Until it is set every data call fails
with [`remote.daemon-not-configured`](errors.md#remotedaemon-not-configured) and `status` is
`error` with `action` `editConfig`.

## Data folder

- `<dataDir>/instance.json`: `{"v":1,"remoteId":"..."}`, the bound instance.
- `<dataDir>/<daemonDeviceId>/group/`: the group folder of that daemon identity (share,
  outbox, peers, hints; layout in [group.md](../lapis-p2p/group.md#data-folder-and-share-layout)).
  The daemon's device id comes from `v1.status` at every connect, so another daemon profile
  never reuses this identity's share or seqs.
- `putBlob` and `getBlob` paths (the engine's staging folder) are used only as given.

## Instance rules

- `configure` binds the instance; `initialize` without it, or `forget`, deletes local state
  only: `peers/`, `blob-incoming/`, `hints/` and the hint state. The share and the rest of
  `outbox.json` are kept, so seqs stay monotonic when the instance is added again; the share
  stays registered with the daemon and no peer is unpaired.
- `forget` (and an `initialize` that forgets the bound instance) answers each parked `getBlob`
  with [`remote.unknown-instance`](errors.md#remoteunknown-instance) (since 0.1.0-beta.2).

## Status

| Group | `state` | `code` | `action` |
| :--- | :--- | :--- | :--- |
| all members online and not stuck | `ok` | | |
| a member offline or stuck | `degraded` | | |
| daemon unreachable | `offline` | `remote.offline` | |
| no `daemon.controlAddress` | `error` | `remote.daemon-not-configured` | `editConfig` |
| `instance.json` cannot be written | `error` | `remote.failed` | |
| store failure | `error` | `remote.failed` | |

An unsaved `instance.json` is reported first (since 0.1.0-beta.2), until a later `configure`
saves it; the instance stays bound for this run, but would be forgotten when the sidecar
starts again.

`detail.members` summarises at most 64 members (names cut to 64 bytes, at most 16 KiB,
`truncated` when cut) with `deviceId`, `name`, `role`, `online`, `state`
(`ok`/`behind`/`offline`/`stuck`), `engineDeviceId` (from the member's head) and `lastPullAt`
(RFC 3339 UTC); [`x.members`](methods.md#xmembers) returns every member uncut.

## Timing

- A background pass every 5 s while the daemon is open (every second while a `getBlob` is
  parked); a lost or failed connection is retried after 1 s, doubling to 30 s.
- `getBlob` waits at most 10 minutes for a member.
- `remoteChanged` at most every 2 s, `statusChanged` at most every 5 s, `log` one per second.

## Host requirements (launcher flow)

1. Run the lapis-p2p daemon and set `daemon.controlAddress` in this extension's config.
2. Pair the user's devices and set each peer's role with `v1.peer.role {peer, role: "full"}`
   on both sides (`admin` also counts as a member; `restricted` does not). Never add a peer
   to the `allow` list of the share `lapis-sync`.
3. Add one remote instance of `remote:p2p-group` on each device.
4. Set `transfer.directory` in the daemon, or the group runs without file transfers.

## Known limits

- No `usedBytes`/`quotaBytes` in `status` (a device group has no meaningful quota).
- No relay: a member only receives what it fetches from members online at the same time.
- Membership changes are seen at the next pass (at most 5 s): the daemon sends no peer events
  for role changes yet.
- See also the [group limits](../lapis-p2p/group.md#limits).

[sync]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.11/protocol/v1/lapis-sync.md#6-remote-sidecar-protocol-p4-core-06
[sidecar]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.11/protocol/v1/lapis-extension-sidecar.md#long-lived-sidecars-remote
