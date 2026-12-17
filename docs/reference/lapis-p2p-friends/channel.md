# `lapis-p2p-friends` channel seam and the fake

The sidecar is generic over two traits (`src/channel/mod.rs`): `AppChannel` (local id,
capability probe, peers, typed topic registration, `send`, `subscribe`) and `Pairing`
(`pair_start`, `pair_accept`). This page holds no template entries: it is prose, so
`just docs-check` reads nothing from it.

Specified by: the lapis-p2p handover "app messages" (section 1 and "Requested by P9-ext-01")
and the lapis-p2p v0.2.0 contract (A1, A2, A7), by name, not copied.

## Send options and errors

`SendMode { queue, ttl_seconds, connect_timeout_seconds }`. The sidecar sends without
`ttlSeconds` as `queue: false, connectTimeoutSeconds: 0` and with it as `queue: true, ttlSeconds,
connectTimeoutSeconds: 0`. Every send error carries a typed `reason` (`SendError::reason`):
`peer-not-connected`, `peer-unsupported`, `no-ack` (all `-32003`), `no-receiver` (`-32003`),
`topic-not-available` (`-32005`), `rate-limited`, `queue-full` (`-32002`), `invalid`,
`not-found` (`-32602`). Every one of them is `unreachable` in the per-transport results.
Topics are not removed on shutdown (v0.2.0 A2): both stay registered.

## What the fake models

| Behaviour | Reference | Tests |
| :--- | :--- | :--- |
| Delivery with the same id and data, ack returns `delivered` | handover 1, send | `fake_delivery.rs` |
| Missing or forbidden topic: immediate nack `-32005`, same message, `Denied` at the receiver | handover 1, nack | `fake_delivery.rs` |
| Topics by role (now and later, never an unpaired peer), by device id, all trusted (modelled as `full` or `admin`) | handover 1, topics | `fake_delivery.rs` |
| Typed topic helpers: set, remove, list; idempotent, per topic | "Requested by P9-ext-01" | `fake_delivery.rs` |
| Offline peer `-32003`; unknown peer, bad topic, data over 64 KiB, bad ttl `-32602` | handover 1, errors | `fake_delivery.rs`, `fake_queue.rs` |
| Connect timeout: wait for the peer up to `connectTimeoutSeconds` (default 30, 0 none) | v0.2.0 A1 | `fake_v020.rs` |
| Peer without `app.messages`: `peer-unsupported` at once | v0.2.0 A1 | `fake_v020.rs` |
| Connected peer without a handler: `no-ack` after 10 virtual seconds | handover 1 | `fake_delivery.rs` |
| No live subscription for the topic: `no receiver`; a queued message stays queued, retried on subscribe, on connect and every 60 s | v0.2.0 A2 | `fake_v020.rs` |
| Receiver dedup of message ids per peer (last 1024, 10 minutes), still acknowledged | v0.2.0 A7 | `fake_v020.rs` |
| Queue: in order on reconnect, `Delivered` events, `Expired` on ttl (default 86400, max 604800), queued message to a refused topic ends `Expired` | handover 1, queue | `fake_queue.rs` |
| Caps 256 messages and 4 MiB per peer: `-32002` `queue-full`; `pending` and `cancel` (unknown id `-32602` `not-found`) | handover 1, queue | `fake_queue.rs` |
| Receiver rate limit 50 messages per second per peer across topics: `-32002` `rate-limited` | handover 1, v0.2.0 A2 | `fake_rate.rs` |
| Feature flag per node (`Missing`), dropped and restored connection (`Lost`, then `Unavailable`) | handover 1 | `fake_features.rs` |
| Single-use pairing codes with a virtual-time lifetime; a daemon restart drops open pairings (and registered topics) | daemon pairing | `fake_pairing.rs` |

All timing is tokio virtual time (`#[tokio::test(start_paused = true)]`, `tokio::time::advance`).
The wait for a connection polls every 100 virtual milliseconds.

## Assumptions of the fake

- "All trusted" means a peer with role `full` or `admin`.
- A queued message that the receiver refuses (topic not offered) ends with `Expired` reason
  `topic-not-available`.
- Queued messages survive a daemon restart; registered topics do not.
