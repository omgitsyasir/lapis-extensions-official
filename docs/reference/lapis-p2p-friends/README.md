# `lapis-p2p-friends`

The friends transport of Lapis: a `Service` sidecar (kind `Service`, permission `friends`) that
carries opaque, size-capped messages between lapis-core and the peers the lapis-p2p daemon
knows. Core owns friend records, envelopes, signatures, forwarding and deduplication; this
sidecar never reads a message.

**Status: contract-first, not released.** It is built against the agreed contract
`p9-identity-friends` (lapis-program). Core v0.1.0-beta.11 (which knows the `friends`
permission) and the lapis-p2p app channel (`app.messages`, `v1.app.*`) are pending, so nothing
is packaged or published and nothing merges to `dev` yet. Core stays pinned at
`v0.1.0-beta.10`.

## The seam

The sidecar is generic over two small traits in `src/channel/`:

- `AppChannel`: local device id, capability probe, peers with their roles, typed topic
  registration, `send` and an event stream (messages, delivery, expiry, denial, peer online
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
