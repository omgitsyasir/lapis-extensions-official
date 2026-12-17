# `lapis-p2p` reference

Peer-to-peer acquisition extension, version 0.2.0-beta.2. Kind `Acquisition`, capability
`acquisition:p2p`. The design is in [DESIGN.md](../../../extensions/lapis-p2p/DESIGN.md) and the
crate [README](../../../extensions/lapis-p2p/README.md); this folder lists every public surface
in the [doc template](../README.md#doc-standard).

The crate also holds the device-group Remote library (`src/group/`, P5-ext-02a): a sync
library with no wire layer or entry point yet ([group.md](group.md)).

The package ships two programs:

- `bin/lapis-p2p-acquire` (`.exe` on Windows), built from this crate (`src/main.rs`): the
  sidecar the host starts for one `acquire`, as the [sidecar protocol][sidecar] describes.
- `bin/lapis-p2p`: the vendored Go daemon from
  [lapis-p2p v0.2.0](https://github.com/omgitsyasir/lapis-p2p/tree/v0.2.0), not built here. The
  launcher starts and supervises it, not lapis-core. The sidecar only drives it over its control
  socket ([daemon.md](daemon.md)) and never starts, stops or reconfigures it.

## Process model

- One request line on stdin (at most 1 MiB), then any number of notifications on stdout
  (`progress`, `log`, `driverState`), then exactly one response line. Nothing else goes to
  stdout; diagnostics go to stderr.
- The sidecar keeps reading stdin; a `cancel` line stops the transfer (see
  [methods.md](methods.md#cancel)).
- Every error is JSON-RPC code `-32000` with a `p2p.*` `data.code` ([errors.md](errors.md)).
- The process exits with status 0 after its response, or 1 if stdout could not be written.

## Files in this folder

| File | Surfaces |
| :--- | :--- |
| [methods.md](methods.md) | `acquire`, the `cancel` notification in, the `progress`, `log` and `driverState` notifications out |
| [errors.md](errors.md) | `-32000` and every `p2p.*` `data.code` |
| [daemon.md](daemon.md) | the daemon control RPCs the sidecar and the device-group library call, and the `v1.event` notification they read |
| [manifest.md](manifest.md) | manifest `kind`, capability, permission and both entry points |
| [group.md](group.md) | the device-group library: design, layout, limits and every `group.*` error code |

## Data folders

- `<dataDir>/daemon.json` (read, `src/daemon/info.rs`): written by the host (the launcher) while
  the daemon runs and deleted when it stops. The sidecar reads at most 64 KiB and needs `v` = 1,
  a non-empty `deviceId`, and a `controlAddress` that is a named pipe (`\\.\pipe\...`) on
  Windows or an absolute socket path on Unix. Other members are ignored. Any problem, or an
  empty `dataDir` with no [`LAPIS_EXTENSION_DATA_DIR`](#lapis_extension_data_dir), is
  [`p2p.daemon-unavailable`](errors.md#p2pdaemon-unavailable). Format:
  [DESIGN.md section 4](../../../extensions/lapis-p2p/DESIGN.md#4-how-the-sidecar-finds-the-daemon).
- `<stagingDir>/.lapis-p2p/` (`src/finalize.rs`, `RECEIVE_DIR`): the daemon receives the pulled
  tree here, as one folder named after the sender's folder. On completion the sidecar moves
  that folder's children up into `<stagingDir>` (replacing what an interrupted finalize left),
  drops a root-level `.lancommander` or `lapis_tree.json`, and removes `.lapis-p2p`. A root
  `.lapis-vanilla` (any case) fails with [`p2p.overlay-present`](errors.md#p2poverlay-present).
- `<dataDir>/group/` (`src/group/layout.rs`): the device-group library's share `lapis-sync`,
  outbox, per-member cursors and inboxes; see [group.md](group.md#data-folder-and-share-layout).
- `driverState` (kept by the host, not a file of the sidecar; `src/state.rs`): a JSON string of
  at most 64 KiB, `{"v":1,"peer","share","treeHash","content":{"actions","version"},
  "transferId","phase"}`, where `phase` is `pull`, `finalize` or `done`. The host seeds it with
  the offer and hands back the latest one on every attempt; see
  [`driverState`](methods.md#driverstate).

Paths a friend supplies (an action's `executable` and `workingDir`) must be plain
`/`-separated relative paths: no backslash, no leading `/`, no `:`, no control character, no
empty, `.` or `..` segment, no segment ending in a dot or space, and no reserved Windows name
such as `CON` or `COM1` (`src/paths.rs`, used by `src/actions.rs`). This is a validation rule,
not a data folder.

## Environment

### `LAPIS_EXTENSION_DATA_DIR`

**Since** 0.1.0

**Params** An absolute path: the extension's data folder. Set by the host for every sidecar
(see [Process model][process]).

**Result** n/a

**Errors** If both `params.dataDir` and this variable are empty or absent, `acquire` fails with
[`p2p.daemon-unavailable`](errors.md#p2pdaemon-unavailable) ("no data folder").

**Events** n/a

**Example** `LAPIS_EXTENSION_DATA_DIR=<lapis data root>/extension-data/lapis-p2p`

**Notes** Read only when `params.dataDir` is empty or missing (`src/acquire.rs`), and only on
the daemon path (`phase` `pull`); it locates `daemon.json`. No other variable is read at run
time. The test-only `LAPIS_P2P_BIN` is read by the ignored loopback tests, not by the program.

[sidecar]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.11/protocol/v1/lapis-extension-sidecar.md
[process]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.11/protocol/v1/lapis-extension-sidecar.md#process-model
