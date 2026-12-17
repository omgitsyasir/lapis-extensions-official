# `lapis-p2p-friends`

The friends transport of Lapis: a `Service` sidecar (kind `Service`, permission `friends`) that
carries opaque, size-capped messages between lapis-core and the peers the lapis-p2p daemon
knows. Core owns friend records, envelopes, signatures, forwarding and deduplication; this
sidecar never reads a message.

**Status: contract-first, not released.** It is built against the agreed contract
`p9-identity-friends` and the lapis-p2p v0.2.0 contract (both in lapis-program, by name, not
copied). The wire, the binary, the manifests and provisional contract fixtures are done and
tested offline on virtual time. What is pending: a core release that knows the `friends`
permission and publishes the real `friend.*` shapes and fixtures (P9-core-03; core is pinned at
`v0.1.0-beta.11`, which does neither) and the lapis-p2p app channel
(`app.messages`, `v1.app.*`). Nothing is packaged or published and nothing merges to `dev` until
both exist. Against today's daemon the binary works as far
as the daemon goes: transport ids, online state and pairing are live, every send is
`unreachable`, and the status names `p2p.app-messages-missing` (or
`p2p.app-messages-unsupported-client` for a daemon that has the feature). The list of what to
replace is in [channel.md](channel.md) ("Replace when real"). Wire: [methods.md](methods.md);
manifest: [manifest.md](manifest.md).

## The seam

The sidecar is generic over two small traits in `src/channel/`:

- `AppChannel`: local device id, capability probe, peers with their roles, the roles with the
  config version and removal of a peer only at that version (`role_snapshot`,
  `remove_peer_if`), the queued message ids and their cancel (`queued_ids`, `cancel_queued`), typed topic registration, `send` and an event stream (messages, delivery, expiry, denial, peer online
  state, connection loss). Specified by the lapis-p2p handover "app messages"; not shipped.
- `Pairing`: single-use invites (`pair_start`, `pair_accept`). Exists in today's daemon.

The `fake` cargo feature (off in the binary, on for every test through a self dev-dependency)
adds `src/fake/`, an in-process network that implements both traits with the semantics of the
handover, on virtual time. See [channel.md](channel.md).

## Contract constants

| Constant | Value |
| :--- | :--- |
| Message cap | 46 KiB of decoded bytes (47104) |
| App data cap | 64 KiB encoded, so the worst case leaves about 2.7 KiB |
| Topics | `lapis.friends` (restricted, full, admin), `lapis.friends.own` (full, admin) |
| Transport | kind `p2p`, id the peer's full device id |
| `ttlSeconds` | 1 to 604800 |

## Configuration

The launcher writes the extension config (`LAPIS_EXTENSION_CONFIG`, a file of at most 64 KiB).
Only one key is read: `daemon.controlAddress`, the lapis-p2p daemon's control address (a named
pipe `\\.\pipe\...` on Windows, an absolute socket path elsewhere; at most 1024 bytes, no NUL).
Without it the sidecar still starts and its status names `p2p.daemon-not-configured`
(`src/config.rs`). The real channel, `DaemonChannel` (`src/daemon/`), connects lazily and again
after a loss; see [daemon.md](daemon.md).

Errors: [errors.md](errors.md). The seam and the fake: [channel.md](channel.md).

## Process and environment

One process, started by the engine with a cleared environment; it serves stdin and stdout until
`shutdown` or the end of stdin, then exits 0. Diagnostics go to stderr, never message bytes, peer
names, params or host params.

### `LAPIS_EXTENSION_CONFIG`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** Not set, missing, over 64 KiB, not JSON, or without a valid `daemon.controlAddress`: the sidecar runs not configured (status `notConfigured`, problem [`p2p.daemon-not-configured`](errors.md#p2pdaemon-not-configured)); every send is `unreachable`.

**Events** n/a

**Example** `LAPIS_EXTENSION_CONFIG=<dataDir>/.lapis/extension-config.json`

**Notes** Read once at start by `src/main.rs`; see Configuration above.

### `LAPIS_EXTENSION_DATA_DIR`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** Not set or not an absolute path: unfinished forgets ([`friend.forgetPeer`](methods.md#friendforgetpeer)) are kept in memory only, a restart loses them, and a stderr line says so.

**Events** n/a

**Example** `LAPIS_EXTENSION_DATA_DIR=<dataDir>`

**Notes** Read once at start by `src/main.rs`. The only file written is `friends/forget-pending.json` (with temporary files in `friends/tmp`).

### `LAPIS_EXTENSION_KIND`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `LAPIS_EXTENSION_KIND=Service`

**Notes** Compared with `Service`; any other value, or none, only adds a stderr line, and the Service protocol is served anyway.
