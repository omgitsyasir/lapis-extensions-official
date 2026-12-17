# `lapis-p2p` manifest

Two manifest templates, [lapis-extension.windows.json](../../../extensions/lapis-p2p/lapis-extension.windows.json)
and [lapis-extension.linux.json](../../../extensions/lapis-p2p/lapis-extension.linux.json),
identical except for `platforms` and the `.exe` of the entry points:

| Field | Value |
| :--- | :--- |
| `schemaVersion` | `2` |
| `id` | `lapis-p2p` |
| `version` | `0.2.0-beta.2`, kept equal to `Cargo.toml` by `tests/manifest.rs` |
| `kind` | [`Acquisition`](#acquisition) |
| `displayName` | `Peer-to-peer (lapis-p2p)` |
| `provides` | [`acquisition:p2p`](#acquisitionp2p) |
| `permissions` | [`network`](#network) |
| `platforms` | `windows` or `linux` |
| `entryPoints` | [`bin/lapis-p2p-acquire`](#binlapis-p2p-acquire), [`bin/lapis-p2p`](#binlapis-p2p) |

`files` is not in the templates: `lapis-extpack` adds it (every file's size and BLAKE3 hash)
when it packs; schema v2 has no `publisherKey` or `signature` (see
[lapis-extension.schema.json][schema] and [lapis-extension-package.md][package]). There is no config schema and no setting for
`lapis-p2p`: the sidecar reads only the request, `daemon.json` and `LAPIS_EXTENSION_DATA_DIR`.

### `Acquisition`

**Since** 0.1.0

**Params** n/a

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `"kind": "Acquisition"`

**Notes** The manifest `kind`. The host runs `entryPoints[0]` for `acquire` operations of the
capability it provides.

### `acquisition:p2p`

**Since** 0.1.0

**Params** n/a

**Result** n/a

**Errors** n/a. The sidecar does not check the request's `capability`.

**Events** n/a

**Example** `"provides": ["acquisition:p2p"]`

**Notes** The only capability: games sent by a friend over lapis-p2p. The host seeds the
offer through `driverState` ([methods](methods.md#acquire)).

### `network`

**Since** 0.1.0

**Params** n/a

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `"permissions": ["network"]`

**Notes** The vendored daemon talks to peers over the network. The sidecar itself only opens the
daemon's local control socket. Permissions tell the player what to expect; they are not a
sandbox.

### `bin/lapis-p2p-acquire`

**Since** 0.1.0

**Params** No command-line arguments; the request comes on stdin.

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `"entryPoints": ["bin/lapis-p2p-acquire.exe", "bin/lapis-p2p.exe"]` (Windows)

**Notes** `entryPoints[0]`, the only program lapis-core starts: the sidecar built from
`extensions/lapis-p2p/src/main.rs` (Cargo binary `lapis-p2p-acquire`) and staged by
`just stage lapis-p2p <platform>`. It must stay first.

### `bin/lapis-p2p`

**Since** 0.1.0

**Params** Not started by lapis-core; the launcher starts and supervises it with its own
arguments (outside this repo).

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `"entryPoints": ["bin/lapis-p2p-acquire", "bin/lapis-p2p"]` (Linux)

**Notes** `entryPoints[1]`, the vendored Go daemon from the lapis-p2p release `v0.2.0`
(MPL-2.0). Listed as an entry point so release unpacking makes it executable on Unix and the
host finds it from the manifest. Staging downloads it and checks it against
`packaging/lapis-p2p/daemon.sha256` and the release's `SHA256SUMS`; its licence files ship as
`LICENSES/lapis-p2p-MPL-2.0.txt` and `LICENSES/lapis-p2p-NOTICE`. See
[DESIGN.md section 2](../../../extensions/lapis-p2p/DESIGN.md#2-package-layout-and-manifest)
and [daemon.md](daemon.md).

[schema]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.11/protocol/v1/lapis-extension.schema.json
[package]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.11/protocol/v1/lapis-extension-package.md
