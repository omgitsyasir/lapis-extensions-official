# lapis-p2p extension: design (roadmap M3a)

Status: the M3b sidecar `lapis-p2p-acquire` is implemented in this crate (packaging is M2c);
the launcher supervisor and P2P UI are L5. Marker words used below: **defined here** means a
format or name this document invents; **proposed lapis-core change** means something
lapis-core does not have today. Everything else exists in the sources listed at the end.
The device-group Remote library (P5-ext-02a/02b) lives in `src/group/` and is described in
[docs/reference/lapis-p2p/group.md](../../docs/reference/lapis-p2p/group.md); it ships as the
separate package `lapis-p2p-sync` (`extensions/lapis-p2p-sync`), and its membership is
launcher-owned (paired `full`/`admin` peers).

## 1. Overview and decision

Decision Q3 = Option B. The extension package ships two programs:

1. The Go daemon from github.com/omgitsyasir/lapis-p2p release `v0.1.0`, tier `standard`
   (binary name `lapis-p2p`, build tags `mesh,proxy`; not the `-core` or `-full` tiers).
2. The Rust sidecar `lapis-p2p-acquire`, which implements the lapis-core sidecar protocol.

lapis-core sidecars are one process per operation, are killed with their job object or
process group, and are killed after 5 minutes without output. The protocol says long-lived
daemons are out of scope for v1 (`protocol/v1/lapis-extension-sidecar.md`, "Who is started"
and "Process model"). Therefore the **host** (lapis-launcher) supervises the daemon, and the
sidecar only drives it for the duration of one `acquire`.

```text
 lapis-launcher (host)
   |  supervises, config, pairing, offers (control socket / named pipe, JSON-RPC v1)
   v
 +-----------+   control socket/pipe    +-------------------+
 | lapis-p2p |<-------------------------| lapis-p2p-acquire |
 |  daemon   |   (v1.transfer.pull ...) |  (one per acquire)|
 +-----------+                          +-------------------+
   ^    |                                       ^
   |    | QUIC / TCP / relay, ALPN lapis-p2p/1  | stdin/stdout JSON-RPC
   |    v                                       |
 peer daemon (friend)                    lapis-core engine (enqueue -> acquire)
```

No lapis-core change is needed for M3b: the daemon endpoint is solved by `daemon.json` in
`dataDir` and the offer reaches the sidecar through `TransferRequestDto.driver_state`. Two
lapis-core changes are proposed for L5 (section 10).

## 2. Package layout and manifest

One zip per platform, named as in `lapis-extension-releases.md`:
`lapis-extension-windows.zip` and `lapis-extension-linux.zip`. Release tag prefix is
`lapis-p2p-` (release `lapis-p2p-v0.1.0`, roadmap M3b). Linux is linux/amd64 only for
v0.1.0.

```text
lapis-extension.json
bin/lapis-p2p-acquire[.exe]      sidecar (entryPoints[0])
bin/lapis-p2p[.exe]              pinned daemon (entryPoints[1])
LICENSES/lapis-p2p-MPL-2.0.txt   daemon licence (MPL-2.0)
LICENSES/lapis-p2p-NOTICE        NOTICE file from the lapis-p2p repo
```

`entryPoints[0]` MUST be the sidecar: core starts only `entryPoints[0]`. The daemon is
`entryPoints[1]` on purpose: release unpacking makes entry points executable on Unix
(`lapis-extension-releases.md`, "The asset"), and the host finds the daemon from the
manifest instead of guessing.

Windows:

```json
{
  "schemaVersion": 2,
  "id": "lapis-p2p",
  "version": "0.1.0",
  "kind": "Acquisition",
  "displayName": "Peer-to-peer (lapis-p2p)",
  "provides": ["acquisition:p2p"],
  "permissions": ["network"],
  "platforms": ["windows"],
  "entryPoints": ["bin/lapis-p2p-acquire.exe", "bin/lapis-p2p.exe"],
  "files": [
    { "path": "bin/lapis-p2p-acquire.exe", "size": 0, "blake3": "<64 hex>" },
    { "path": "bin/lapis-p2p.exe", "size": 0, "blake3": "<64 hex>" },
    { "path": "LICENSES/lapis-p2p-MPL-2.0.txt", "size": 0, "blake3": "<64 hex>" },
    { "path": "LICENSES/lapis-p2p-NOTICE", "size": 0, "blake3": "<64 hex>" }
  ]
}
```

Linux: the same, with `"platforms": ["linux"]` and `"entryPoints": ["bin/lapis-p2p-acquire",
"bin/lapis-p2p"]` (paths in `files` without `.exe`).

Package-time supply chain (M3b release workflow):

1. Download `lapis-p2p_v0.1.0_windows_amd64.exe` / `lapis-p2p_v0.1.0_linux_amd64` and
   `SHA256SUMS` from the v0.1.0 GitHub release (asset names from `scripts/build.sh`:
   `<tier>_<VERSION>_<os>_<arch>[.exe]`).
2. Verify the SHA-256 against `SHA256SUMS` and against a SHA-256 pinned in this repo,
   `packaging/lapis-p2p/daemon.sha256` (defined here), so a re-tagged upstream release
   cannot change the binary.
3. Rename to `bin/lapis-p2p[.exe]`. The BLAKE3 in `files[]` then covers the renamed file like
   any other file.

## 3. Daemon lifecycle (owned by the host)

**(a) Paths.** `dataDir` is `<data root>/extension-data/lapis-p2p/` (the extension's data
folder, sidecar spec "Process model"; keyed by id, so it survives updates). The daemon home
is `<dataDir>/p2p` and the profile is `lapis`: config and identity in `<dataDir>/p2p/lapis/`,
state in `.../lapis/state/`. On Linux the control socket is `<home>/<profile>/control.sock`
(`pkg/config/profile.go` `ResolvePaths`, `paths_unix.go`). On Windows it is the named pipe
`\\.\pipe\lapis-p2p-<sha256(configDir)[:16]>-lapis` (lapis-p2p `CLAUDE.md` section 9).
The data root is the Tauri `app_data_dir` for identifier `dev.lapis.launcher`.

Linux socket paths must be shorter than 104 bytes (`maxSocketPath` in `paths_unix.go`). If
`<home>/lapis/control.sock` would be 100 bytes or more, the host creates
`$XDG_RUNTIME_DIR/dev.lapis.launcher/p2p` as a symlink to the real home and passes that as
`--home` (`ResolvePaths` only calls `filepath.Abs`, it does not resolve links). Without
`XDG_RUNTIME_DIR` the status is Failed with "data folder path too long".

**(b) When it runs.** Exactly while the installed `lapis-p2p` record in `engine.extensions()`
has `enabled == true`, `problem == None`, provides `acquisition:p2p`
and won the key in `registry()` (no conflict). Re-evaluate after the engine opens, on every
`ExtensionsChanged` event, and after `set_enabled`, install, update (`update_extension`) and
uninstall. A version change means: stop the old daemon, start from the new folder.

**(c) Pre-start checks.**

1. Read `<folder>/lapis-extension.json` via the record's `folder`; require `entryPoints[1]`
   to be `bin/lapis-p2p[.exe]`.
2. Recompute BLAKE3 and size of that file and compare with its `files[]` entry. Core
   re-verifies only what it starts itself, so the host must re-check right before spawn.
3. Run `<daemon> capabilities --json` (offline command, `docs/cli-reference.md`). Require
   `protocols.controlApi == "v1"`, version major.minor `0.1` (`version.Info.version`, for
   example `v0.1.0`), `tier == "standard"`, and `features` containing `transfer`,
   `transfer.multisource`, `pairing`, `roles` (`pkg/capabilities/capabilities.go`).

Any mismatch means status Incompatible and no restart.

**(d) Start.** `<daemon> --home <home> --profile lapis --json daemon --init`
(`docs/embedding.md`, "Control socket"), working directory = home, no console window on
Windows. Put it in a job object with kill-on-close (Windows) or its own process group plus
parent-death signal (Linux), so a crashed launcher does not leak it. Read stdout NDJSON
continuously (never let the pipe fill). The first event of type `daemon.started` gives
`data.controlAddress`, `data.deviceId`, `data.version` (`DaemonStartedData` in
`pkg/events/events.go`). Start timeout is 20 s. stderr goes to the launcher log.

Exit code 7 (daemon already running, `docs/cli-reference.md` exit codes) means an orphan
holds `daemon.lock`: run `<daemon> --home <home> --profile lapis --json status` to get
`controlAddress`, send `v1.daemon.shutdown`, wait 5 s, retry once. Exit code 6 or 8 means
Failed with the message.

**(e) After started.** Connect to `controlAddress` (Unix socket or named pipe, same user;
the socket is 0600 with `SO_PEERCRED`, the pipe DACL is user plus SYSTEM). Call
`v1.capabilities` (same checks as c), `v1.events.subscribe` with
`types: ["daemon.*","peer.*","pair.*","transfer.*"]`, then `v1.status`.

First-run baseline via `v1.config.set`: `device.name` = OS host name unless the user set
one; leave `discovery.local` enabled; `mesh.enabled` false, `proxy.enabled` false,
`control.http.enabled` false (these are the defaults; the host re-asserts them on each
start); `transfer.directory` = `<home>/lapis/inbox`. Relays and `discovery.global` stay
empty unless the user adds them in Settings (lapis-p2p has no default endpoints, `CLAUDE.md`
section 1).

**(f) Publish.** Write `daemon.json` for the sidecar (section 4) and call engine
`set_p2p_available(true)` (proposed lapis-core change 1).

**(g) Health.** Process alive, control connection open, and `v1.status` answered within 5 s,
checked every 30 s. Two failures in a row: kill and restart.

**(h) Restart policy** (prior art `P2PDaemon.cs` `RestartDelays`): delays 1 s, 5 s, 30 s.
The counter resets after 10 minutes in Running. After the third failure the status is Failed
with the last stderr line; the UI offers a manual Retry.

**(i) Stop** (extension disabled, removed or updated,
launcher exit). In order:

1. `engine.pause()` every active job with `driver_key == "p2p"`, so they resume later
   instead of failing.
2. Delete `daemon.json`; call `set_p2p_available(false)`.
3. Send `v1.daemon.shutdown`; wait up to 5 s for exit; then kill the process tree.

Launcher exit must leave no `lapis-p2p` process (roadmap E2E step 9). The identity in
`<dataDir>/p2p` is kept when the extension is disabled or updated; deleting it is the
explicit "Forget this device" action.

UI status values: Unavailable (not installed or enabled), Starting, Running, Incompatible,
Failed (with detail).

**(j) Firewall.** Windows Defender Firewall keys rules on the exe path. The path is
versioned (`<extensions>/lapis-p2p/<version>/bin/lapis-p2p.exe`), so every update may prompt
again (lapis-p2p `CLAUDE.md` section 12). See open risks.

## 4. How the sidecar finds the daemon

Facts: the sidecar's environment is cleared to `PATH`, `SystemRoot`/`TEMP`/`TMP` or
`HOME`/`TMPDIR`, `LAPIS_EXTENSION_ID`, `LAPIS_EXTENSION_DATA_DIR`, `LAPIS_PROTOCOL_VERSION`.
It gets no arguments, and `acquire` params carry `dataDir` (sidecar spec "Process model" and
"acquire"). lapis-core has no host-supplied sidecar config, so no core change is needed.

Design: after the daemon is Running the host writes `<dataDir>/daemon.json` atomically
(temp file plus rename) and deletes it on stop. Format (defined here):

```json
{"v":1,"controlAddress":"...","deviceId":"...","version":"v0.1.0","pid":1234,
 "startedAt":"2026-01-01T00:00:00Z"}
```

The sidecar reads it from `params.dataDir` (fallback `LAPIS_EXTENSION_DATA_DIR`), connects,
calls `v1.status` and requires the same `deviceId`. A missing file, a connect failure or a
different `deviceId` gives error `data.code` `p2p.daemon-unavailable`, `retryable: true`,
`action`: "Open Lapis and check that the P2P extension is enabled and running."

Trust note: the file lives in the user's own data folder, the same trust boundary as the
user account. The sidecar never starts, stops or reconfigures the daemon and never touches
`<dataDir>/p2p`.

Rust note for M3b: Unix socket via `std::os::unix::net::UnixStream`; the Windows pipe is
opened as a file (`std::fs::OpenOptions`, read plus write, on the pipe path) or with tokio's
named pipe client. The workspace forbids `unsafe`. The sidecar uses two control connections
(one for requests, one for events) because a synchronous Windows pipe handle cannot read and
write concurrently; there is no tokio. The daemon (go-winio `ListenPipe`) has only one connectable pipe instance per pending `Accept`, so a client opening a connection right after another one can get `ERROR_PIPE_BUSY` (231); every Windows client of the control pipe, including the launcher's future control client (L5), must retry PIPE_BUSY with a short bounded backoff (the sidecar retries up to ~5 s), as go-winio's own `DialPipe` does.

## 5. Offers: share naming and the offer card

**(a) Game share name.** `t-` plus the first 40 lowercase hex chars of the game's tree hash
(`tree:blake3:<64 hex>`), as in prior art `P2PNames.ShareFor`. It is a valid lapis-p2p share
name (DNS label, `labelRe` in `pkg/config/services.go`, at most 63 chars) and is identical
on every device holding that build, which is what `autoSources` needs. Share config entry
(`config.shares`, `ShareConfig`): `{name, path: <install folder>, allow: [<friend
DeviceIDs>]}`. Never `allowAllTrusted`.

**(b) Extension share name.** The requested form `x-<id>-<version>` is not a valid share
name in general (ids and versions may contain `.`, `_`, `+`, upper case, and be 64 chars;
schema `$defs/name` and `version`). Encoding (defined here): `x-` + lowercase(id) + `-` +
lowercase(version), every char outside `[a-z0-9-]` replaced by `-`, runs of `-` collapsed,
trimmed to a valid label. If the result is longer than 63 chars use `x-` + first 40 hex of
BLAKE3(zip). The card carries the real id, version and the zip's BLAKE3, so a collision
after encoding cannot install the wrong package. The shared path is the single file
`lapis-extension-<platform>.zip`.

**(c) Offer card (defined here).** lapis-p2p cannot show a peer what is shared with it, so
an offer is pushed: the sender writes a JSON card
`<home>/lapis/outbox/<friend DeviceID>/lapis-offer-<share>.json` (at most 64 KiB) and calls
`v1.transfer.send {peer, path}` (`pkg/node/transfers.go`). The friend's daemon emits
`transfer.offered {id, deviceId, name, files, bytes}` (`TransferOfferedData`) and the
transfer stays pending (restricted peers need approval, `CLAUDE.md` 8.9).

Game card:

```json
{"lapisOffer":1,"kind":"game","share":"t-...","treeHash":"tree:blake3:<64 hex>",
 "canonicalId":"steam:70","title":"...","sizeBytes":0,"fileCount":0,
 "actions":[],"version":{"buildId":null,"branch":null,"label":null,"updatedAt":null},
 "offeredAt":"RFC 3339"}
```

`actions` use the shape of `acquire` result `content.actions`; `version` members are all
optional.

Extension card:

```json
{"lapisOffer":1,"kind":"extension","share":"x-...","id":"...","version":"...",
 "displayName":"...","platform":"windows","sizeBytes":0,
 "blake3":"<zip BLAKE3>","offeredAt":"RFC 3339"}
```

**(d) Sender preconditions.**

- Game: state Installed and installed here; `canShareP2P` true (`GameCapabilities`,
  `lapis-domain/src/capabilities.rs`); not running; no `.lapis-vanilla` folder in the
  install root; and `lapis_fs::hash_tree(install folder)` (`crates/lapis-fs/src/tree.rs`)
  equals the recorded tree hash. Otherwise refuse with "files changed since install; verify
  or reinstall first". The two checks guard different things: the `.lapis-vanilla` check is
  the overlay guard (lapis-tree-v1 excludes root `.lapis-vanilla`, `.lancommander` and
  `lapis_tree.json` and restores overlay-replaced files from the overlay manifest, so an
  overlaid tree still hashes to the base hash); the hash check is the guard against saves and
  edits in the folder. Root `.lancommander` and `lapis_tree.json` are therefore sent unhashed;
  the receiver strips them (section 7, step 9).
- Extension: record `problem == None`. The host
  rebuilds `lapis-extension-<platform>.zip` from the installed `{id}/{version}` folder:
  `lapis-extension.json` plus exactly the `files[]` entries at the zip root
  (`lapis-extension-releases.md`, "The asset"). The per-file BLAKE3 hashes still match because
  they cover the files, not the zip bytes.

**(e) Share upkeep.** Upsert through `v1.config.get {path:"shares"}` and `v1.config.set
{path:"shares", value:[...]}` (the host is the single writer). A friend leaves `allow` when:
the sender withdraws the offer; 7 days pass; that friend's pull completes (outgoing
`transfer.completed` with that share); the friend is removed; or the game is uninstalled or
moved. A share with an empty `allow` list is removed. The host removes a game's share
while the game runs and whenever an overlay is applied (overlays can be applied outside a
run). It restores the share only after re-running the `.lapis-vanilla` absence and
`hash_tree` checks of (d); if either fails the share stays withdrawn. A pull in flight then
fails as "source changed" and is retried later.

## 6. Receiving: incoming offers

On `transfer.offered` from peer P the host applies these rules:

- If P is not a paired peer in `v1.peers.list`, or the name does not match
  `^lapis-offer-(t-[0-9a-f]{40}|x-[a-z0-9-]{1,61})\.json$`, or `files != 1`, or
  `bytes > 65536`: call `v1.transfer.reject {id}` automatically. Rejecting is always safe;
  nothing else is ever accepted automatically.
- Transfers from group members (role `full`) named `lapis-sync-<deviceId>-<seq>.json` are
  device-group push hints. They are auto-accepted into `transfer.directory` because members
  are `full`; the host must not reject or delete them (the group library reads and deletes
  them; see [group.md](../../docs/reference/lapis-p2p/group.md)).
- Matching offers appear in the UI as "P offers a game/extension" with Accept and Decline.
  Decline calls `v1.transfer.reject`.
- Accept calls `v1.transfer.approve {id, directory: <home>/lapis/inbox/<id>}`; only the
  card (64 KiB at most) moves.

On `transfer.completed`, parse the card strictly, then delete it:

- `lapisOffer == 1`; `share` equals the file name's share.
- Game: `share == "t-" + first 40 hex of treeHash`; `treeHash` matches
  `^tree:blake3:[0-9a-f]{64}$`; `canonicalId` parses as a lapis `CanonicalId`; `title` is 1
  to 256 chars without control chars; `sizeBytes` and `fileCount` are above 0. Actions are
  kept only with `name`, `executable`, `arguments`, `workingDir`, `isPrimary`, `os`, `id`,
  `kind`, `arch`; `env`, `runtime`, `branch`, `requiresDlc` are dropped. Action safety: at
  most 16 actions; `name` at most 128 chars, `executable` and `workingDir` at most 512,
  `arguments` at most 16 entries of at most 512 chars each, none with control chars;
  `executable` and `workingDir` must pass `lapis_fs::safe_relative_path` (not absolute, no
  `..` segment, no drive letter or `:`, no UNC, no backslash, no empty segment), as in core's
  inside-install rule. A card with any violation is dropped as `p2p.bad-offer` (the UI says
  "offer is invalid"). The same checks are repeated in the sidecar at finalize (section 7,
  step 9), because `driverState` is the only thing the sidecar trusts.
- Extension: `platform` equals this OS and `blake3` is 64 hex.
- `workingDir` that is empty or `.` counts as absent.

**Game install.** The UI shows title, size, sender, free space (needs `sizeBytes` + 5%) and a
library folder picker. Install calls `engine.enqueue(TransferRequestDto{ canonical_id,
title, source: GameSource{kind: Peer, driver_key: "p2p", scope: P's DeviceID, external_key:
share, label: P's name, manifest_hash: treeHash}, driver_key: "p2p", kind: Swarm,
destination, expected_tree_hash: treeHash, driver_state: <initial driverState, section 7>,
metadata: default })` (`lapis-engine/src/dto.rs`). Provider lookup finds the extension
providing `acquisition:p2p` (`docs/extensions.md`, "Provider lookup").

**Extension install.** Engine transfers are for games, so the host pulls the zip itself:
`v1.transfer.pull {peer: P, share, directory: <home>/lapis/inbox/<id>}`, shows
`transfer.progress`, checks size and BLAKE3 against the card, then calls
`engine.install_extension_file(zip)` (proposed lapis-core change 2). Before hashing, the host
requires `<home>/lapis/inbox/<id>` to contain exactly one entry, a regular file (not a link or
folder) named `lapis-extension-<platform>.zip`; anything else is rejected as `p2p.bad-offer`
and the inbox folder is deleted. `install_extension_file` installs it with source `file`,
disabled; the UI asks the user for consent once and then calls `set_enabled(id, true)`
(lapis-core `docs/extensions.md`, "Where an extension came from"). An id already installed from a GitHub release
is refused (`sourceConflict`) and the UI says so.

## 7. The acquire flow (`lapis-p2p-acquire`)

Request fields are those of `acquire` in the sidecar spec. The sidecar keeps one piece of
state, `driverState` (a JSON string, at most 64 KiB; format defined here):

```json
{"v":1,"peer":"<DeviceID>","share":"t-...","treeHash":"tree:blake3:...",
 "content":{"actions":[],"version":{}},"transferId":null,"phase":"pull"}
```

`transferId` is `null` or a string; `phase` is `pull`, `finalize` or `done`. The host sets the
initial value through `TransferRequestDto.driver_state`; the engine hands it back as
`params.driverState` on every attempt (`lapis-transfers/src/download.rs` uses
`job.driver_state`; `request.rs` `new_records`). The sidecar re-sends the whole object in
every `driverState` notification (`{"state": "<json string>"}`), so peer, share and content
are never lost.

Steps:

1. Read the request line. Missing or invalid `driverState`: error `p2p.no-offer`,
   `retryable: false`.
2. Find and check the daemon (section 4). If `phase` is `finalize` or `done`, the sidecar
   skips steps 2 to 8 and finalizes without the daemon (step 9).
3. `v1.events.subscribe {types:["transfer.*"]}`.
4. If `transferId` is set, look it up in `v1.transfer.list`: requested, offered, pending,
   active or waiting means attach; completed means go to finalize; failed, cancelled,
   rejected or absent means start a new pull. New pull: `v1.transfer.pull {peer, share,
   directory: <stagingDir>/.lapis-p2p, autoSources: true}`. Pulled transfers are accepted
   automatically (`pkg/transfer/manager.go` `Pull`); `autoSources` probes other connected
   trusted peers for the same share and every chunk is BLAKE3-verified. Emit `driverState`
   with the new `transferId`. Files land in `<stagingDir>/.lapis-p2p/<sender's folder
   name>/`, because a received tree is rooted at the sent directory's own name
   (lapis-p2p `CLAUDE.md` 8.4, "Manifest").
5. Progress. On each `transfer.progress` or `transfer.accepted` for this id send `progress
   {bytesDone, bytesTotal, bytesPerSecond}` (rate computed by the sidecar from `bytesDone`
   deltas), at most once per second. Also send a heartbeat `progress` (unchanged values
   count) at least every 15 s whatever happens, so there is always a line within the 30 s
   target and far inside the 5 minute kill (sidecar spec, "Codes the host produces"). Poll
   `v1.transfer.list` every 10 s as the source of truth in case events were dropped
   (`events.dropped`). `transfer.source` events become log lines ("source <peer>: <state>").
6. Cancel. Keep reading stdin. On `cancel`: send `v1.transfer.cancel {id}` (the daemon then
   removes its partial `.lapis-tmp` files; finished files stay and are reused by delta sync
   on resume), emit `driverState` with `transferId` null and `phase` `pull`, answer error
   `p2p.cancelled` (`retryable: true`) and exit.
7. Waiting. If the transfer stays `waiting` (peer offline) for 15 minutes, cancel it the same
   way and answer `p2p.peer-offline`, `retryable: true`, `action`: "Ask your friend to open
   Lapis, then resume."
8. Failure mapping from `transfer.failed` or the status error:

   | Condition | `data.code` | retryable | action |
   | :--- | :--- | :--- | :--- |
   | `share not available` | `p2p.share-unavailable` | no | Ask your friend to offer the game again. |
   | source changed / different content | `p2p.source-changed` | yes | |
   | rejected or cancelled by the sender | `p2p.cancelled-by-peer` | no | |
   | disk errors | `p2p.disk` | no | |
   | anything else | `p2p.transfer-failed` | yes | |

   All codes match `^[a-z0-9][a-z0-9._-]{0,63}$` (sidecar spec, "Error").
   A `rejected` status whose reason contains "ID in use" is lapis-p2p v0.1.0's duplicate-pull
   race (the puller re-sends a pending pull on connect; the sharer rejects the copy), not a
   refusal by the friend. The sidecar cancels that id, emits `driverState` with `transferId`
   null, logs, and starts a new pull, up to 3 pulls per acquire; after that it reports
   `p2p.cancelled-by-peer` as before.
9. Finalize on completed. Set `phase` `finalize` in `driverState`. `<stagingDir>/.lapis-p2p`
   must hold exactly one folder. If that folder's root contains `.lapis-vanilla` (any case):
   `p2p.overlay-present`, `retryable: true` (the sender had an overlay applied). Remove a
   root-level `.lancommander` folder or `lapis_tree.json` file if present (excluded from
   lapis-tree-v1 anyway). Move every child of the folder into `<stagingDir>` (rename on the
   same volume; if a destination already exists from an interrupted finalize, replace it),
   remove `.lapis-p2p`, set `phase` `done`. Before responding, re-run the section 6 action
    checks on `content.actions` and require every `executable` to exist as a regular file
    (not a symlink) in the moved tree; otherwise error `p2p.bad-offer`, `retryable: false`.
10. Respond `{expectedTreeHash: treeHash, content: {actions, version}}`. The engine verifies
    the staged files against the job's expected tree hash and fails with `tree.mismatch`
    (`lapis-transfers/src/finalize.rs`) on any difference. Delivering `actions` keeps the
    game Installed rather than Staged (`docs/extensions.md`, "Protocol"). `savePaths` are never
    delivered in the MVP.

## 8. Security and trust model

- Only paired devices connect: PAKE pairing bound to the TLS exporter and DeviceID-pinned
  mTLS (lapis-p2p `CLAUDE.md` 8.1, 8.3).
- Friends are role restricted (pairing never sets a role, `CLAUDE.md` 8.9). The host never
  raises a role, never sets `autoAccept`, never uses `allowAllTrusted`, and never enables
  mesh, proxy, exitNode, relayServer, discoveryServer or the HTTP API.
- Shares are read-only offers to named friends. Permission is re-checked on every request;
  unknown and forbidden shares look the same.
- No auto-accept: only the user's Accept approves a card and only the user's Install starts a
  pull; anything else is rejected.
- The receiver verifies every chunk (BLAKE3), the manifest against the offer, the whole tree
  against lapis-tree-v1 (engine), and an extension zip against the card BLAKE3 and then
  with the same integrity checks (per-file hashes, layout, platform) and the same install-time
  consent, exactly like a GitHub install. The sender cannot make anything run.
- Overlays and emulator files are never sent: the `.lapis-vanilla`-absent check is the
  overlay guard (the tree hash ignores overlays), re-run before a share is restored; no
  offers of running games; `.lapis-vanilla` refused on receive and by the engine tree check.
- Saves are not sent in the MVP (`savePaths` dropped; in-folder changes are caught by the
  pre-offer tree hash).
- Actions from a friend are validated (section 6): relative safe paths only, executable must
  exist in the received tree, counts and lengths capped. This runs in the launcher on
  receipt and in the sidecar at finalize. lapis-core will add the same relative-path and
  exists validation for acquire-delivered actions engine-side (planned in lapis-core
  milestone M1b; today core checks only the describe/refresh path in `refresh_check.rs`),
  so the sidecar check is defense in depth.
- The daemon runs with the user's rights only; its control socket or pipe is user-only.
- Residual risk: the game's files, including its executables, come from a paired friend and
  run with the player's rights on Play. The tree hash in the card is supplied by the same
  friend, so the checks prove integrity and safe paths, not that the content is benign.
  Trusting a friend's offer means trusting that friend (and their machine) like any download.
- Permissions are not a sandbox (`docs/extensions.md`), so the install confirmation must say
  the package runs a background network service.

## 9. What the launcher (L5) needs from the daemon

| UI feature | Calls and events |
| :--- | :--- |
| Status, own device | `v1.status` (`deviceId`, `deviceName`); `daemon.*` events |
| Pair by code | `v1.pair.start {mode:"code", ttlSeconds?}` returns `pairing.Info {sessionId, code, expiresAt}`; other device `v1.pair.accept {code, name?}`; `-32004` = wrong code; `pair.succeeded` / `pair.failed`; `v1.pair.cancel {sessionId}` |
| Pair by invite URI | `v1.pair.start {mode:"invite"}` returns a URI `lapis://pair?v=1&id=...`; `v1.pair.accept {code: <uri>}`; registering the `lapis://` URL scheme in the launcher is optional for v0.1.0 |
| Friends list | `v1.peers.list` returns `peers.Status {deviceId, name, role, state, transport, rttMillis}`; `peer.connected` / `peer.disconnected` |
| Rename friend | `v1.peer.set {peer, name}` |
| Remove friend | `v1.peers.remove {deviceId}` plus removal from every share `allow` list |
| Offer game / extension | section 5: `v1.config.set` shares plus `v1.transfer.send` |
| Incoming offers | `transfer.offered` plus `v1.transfer.list` pending items matching the card pattern |
| Accept / decline | `v1.transfer.approve` / `v1.transfer.reject` |
| Progress | engine `TransferJob` events for games; `transfer.progress`, `transfer.completed`, `transfer.failed` for extension zips and outgoing uploads (`bytesDone`/`bytesTotal` from `transfer.Status`) |
| Withdraw an offer | edit shares; `v1.transfer.cancel` for an outgoing transfer |
| Settings (optional) | device name (`device.name`), `relays`, `discovery.global` (empty by default) |

Also: engine `set_p2p_available` drives `GameCapabilities.can_share_p2p` (serialized
`canShareP2P`), which the UI uses to show "Offer to a friend".

## 10. Proposed lapis-core changes (for L5 only)

1. **`LapisEngine::set_p2p_available(bool) -> Result<()>`** (proposed lapis-core change).
   Touches `crates/lapis-engine/src/library.rs`. Today `capability_context()` (lines 80-85)
   always uses `CapabilityContext::default()`, so `p2p_available` is never true and
   `can_share_p2p` is always false. Add a flag in `Inner` (like the connectivity watch), use
   it in `capability_context`, and publish an event when it changes so clients refresh
   capabilities. Needed so the UI can offer games at all.
2. **`LapisEngine::install_extension_file(archive: &Path) -> Result<InstalledExtension>`**
   (proposed lapis-core change). Touches `crates/lapis-engine/src/installs.rs` (and reuses
   `crates/lapis-extensions/src/unpack.rs`). It installs a local
   `lapis-extension-<platform>.zip` through the same unpack and commit path as
   `install_extension`, with the same archive rules (`lapis-extension-releases.md`, "The
   asset": `badArchive`, `invalidManifest`, `notUsable`, platform). Result: disabled, source
   `file` (not updatable: `update_extension` answers
   `notFromRelease`), `sourceConflict` when the id came from a GitHub repository; publishes
   `ExtensionsChanged`. Needed so a friend-sent extension can be installed; without it the
   launcher would have to re-implement zip validation.

## 11. MVP acceptance (M3b and L5)

**(a) M3b offline tests in `just verify`:** `driverState` and card parsing and validation;
share-name encoding (`t-` and `x-`); error-code mapping; finalize flattening including
resume after a partial move and the `.lapis-vanilla` refusal; heartbeat timing with an
injected clock (no gap over 30 s); and an end-to-end acquire against a fake daemon (a
JSON-RPC server on a temp Unix socket or named pipe, scripted from `fixtures/p2p/`) that
checks the exact stdout lines and the Delivery.

**(b) Two-profile loopback test** (M3b, `#[ignore]`, real daemon path in env
`LAPIS_P2P_BIN`, no internet): profiles A and B under one temp `--home`, each started with
`daemon --init --json` and `listen.addresses` set to loopback `quic://` and `tcp://` ports;
trust via `v1.peers.add {deviceId, addresses}` plus one variant using `v1.pair.start
{mode:"invite"}` / `v1.pair.accept`. A shares `fixtures/p2p/small-game` (nested folder, empty
file, Linux executable) as `t-<hash>` allowed for B and sends a card; B approves it. The test
writes `daemon.json` for B, runs `lapis-p2p-acquire`, and asserts progress lines, a result
whose `expectedTreeHash` equals the fixture's lapis-tree-v1 root, and a staged tree with no
`.lapis-p2p` left. Negative cases: share not allowed gives `p2p.share-unavailable`; cancel
mid-way then resume completes; a card action with `..` or an absolute executable is refused.

**(c) L5 / E2E:** roadmap E2E step 7 (pair the second machine; send the game and the HUD
extension; the receiver launches the game, which shows `GameSourceKind::Peer`) and step 9
(no `lapis-p2p` process after launcher exit). Disabling the extension stops the daemon
within 5 s and pauses p2p jobs.

## 12. Out of scope for v0.1.0

Save sync over P2P (now the device-group Remote, P5-ext-02; see
[group.md](../../docs/reference/lapis-p2p/group.md)); co-op service tunnels, broadcast bridge,
mesh, proxy, exit node; internet short codes (rendezvous); default relays or discovery
servers; linux arm64 (the `lapis-p2p_v0.1.0_linux_arm64` asset exists but is not packaged)
and macOS packages; sending a game to a friend on another OS; update offers between friends;
automatic re-offers; letting friends browse a library; a daemon shared with the user's own
lapis-p2p profile; in-process embedding (`pkg/lapis` is Go); raising roles above restricted;
Bao sub-chunk verification.

## 13. Open risks

- Windows Firewall prompts on every versioned update path (`CLAUDE.md` 12); Linux socket
  path length (mitigated by the runtime-dir symlink).
- Games that write into their install folder cannot be offered until verified; a pull racing
  a game launch fails as source changed (retryable); one active p2p pull per game.
- `daemon.json` is writable by any same-user process, and the daemon is checked only at start
  (TOCTOU against a same-user attacker, same as core's own model).
- The features used are marked experimental in capabilities (`transfer`,
  `transfer.multisource`, `pairing`, `roles`).
- The host must keep draining daemon stdout or the daemon blocks.
- Friend-supplied game executables run on Play with the player's rights; the tree hash and
  path checks prove integrity and safe paths, not that the content is benign (section 8).
- LAN multicast discovery may be blocked on Public networks; relay needs a user-configured
  relay.

## 14. Sources

lapis-core (`F:/Projects/lapis-core`):
`docs/extensions.md`, `protocol/v1/lapis-extension-sidecar.md`,
`protocol/v1/lapis-extension.schema.json`, `protocol/v1/lapis-extension-releases.md`,
`protocol/v1/lapis-tree-v1.md`, `crates/lapis-transfers/src/provider.rs`,
`crates/lapis-transfers/src/request.rs`, `crates/lapis-transfers/src/download.rs`, `crates/lapis-transfers/src/finalize.rs`,
`crates/lapis-engine/src/dto.rs`, `crates/lapis-engine/src/library.rs`,
`crates/lapis-engine/src/installs.rs`, `crates/lapis-domain/src/capabilities.rs`,
`crates/lapis-domain/src/source.rs`, `crates/lapis-domain/src/transfer.rs`,
`crates/lapis-fs/src/tree.rs`.

lapis-p2p v0.1.0 (`F:/Projects/lapis-p2p`):
`CLAUDE.md`, `docs/embedding.md`, `docs/cli-reference.md`, `pkg/node/rpc.go`,
`pkg/node/transfers.go`, `pkg/node/access.go`, `pkg/events/events.go`,
`pkg/capabilities/capabilities.go`, `pkg/config/profile.go`, `pkg/config/paths_unix.go`,
`pkg/config/services.go`, `pkg/transfer/manager.go`, `scripts/build.sh`.

Prior art (`F:/Projects/Lapis/Lapis.Launcher.Drivers.P2P/`): `P2PDaemon.cs`, `P2PNames.cs`,
`P2PAcquisitionDriver.cs`.

Roadmap: `F:/Projects/v0.1.0-ship-roadmap.md` (Decisions Q3, M3a/M3b/L5, E2E steps 7 and 9).
