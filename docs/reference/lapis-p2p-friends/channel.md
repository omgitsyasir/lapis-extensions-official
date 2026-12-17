# `lapis-p2p-friends` channel seam and the fake

The sidecar is generic over two traits (`src/channel/mod.rs`): `AppChannel` (local id,
capability probe, peers, typed topic registration, `send`, `subscribe`) and `Pairing`
(`pair_start`, `pair_accept`). This page holds no template entries: it is prose, so
`just docs-check` reads nothing from it.

Specified by: the lapis-p2p handover "app messages" (section 1 and "Requested by P9-ext-01")
and the lapis-p2p v0.2.0 contract (A1 peer features, A2 app messages, A7 error reasons), by
name, not copied.

## The two implementations

- `FakeNode` (`src/fake/`, cargo feature `fake`): everything, from the texts above.
- `DaemonChannel` (`src/daemon/`): the real part that exists in today's daemon: local id,
  capability probe, peers with role, online state and features, peer events, reconnect and the
  real pairing. Its app methods are gated stubs (`set_topic` and `remove_topic` answer
  `Missing`, `send` answers `Unavailable`) and never call the daemon for app messages. Its
  `subscribe` gives peer events only. See [daemon.md](daemon.md).

Both are tested on the same traits; `tests/daemon_*.rs` use a scripted `Daemon`, never a
socket or a pipe.

## When the real app channel arrives (A2)

Only `src/daemon/app.rs` and `events.rs` change: `v1.app.topics.set {topic, roles}`,
`v1.app.topics.remove {topic}`, `v1.app.send {peer, topic, data, queue?, ttlSeconds?,
connectTimeoutSeconds?}`, and a subscription to the `app.*` events. `v1.events.subscribe` must
leave the `topics` member out when the filter is empty (never send an empty list); `error.data.reason`
maps through `SendError::from_reason`. `peers.Status.lastSeenAt` goes into
`PeerInfo::last_seen_at_ms`.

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
| Topics by role (now and later, never an unpaired peer), by device id, all trusted (every paired peer, restricted included) | handover 1, topics; v0.2.0 A2 | `fake_delivery.rs` |
| Typed topic helpers: set (replaces the whole entry: allow list and all-trusted are gone), remove, list; idempotent, per topic | "Requested by P9-ext-01"; v0.2.0 A2 | `fake_delivery.rs` |
| Offline peer `-32003`; unknown peer (`unknown-peer`), bad topic, data over 64 KiB, bad ttl (`invalid`) `-32602` | handover 1, errors; v0.2.0 A7 | `fake_delivery.rs`, `fake_queue.rs` |
| Connect timeout: wait for the peer up to `connectTimeoutSeconds` (default 30, 0 none) | v0.2.0 A1 | `fake_v020.rs` |
| Peer without `app.messages`: `peer-unsupported` at once | v0.2.0 A1 | `fake_v020.rs` |
| Connected peer that never acknowledges (`set_never_acks`): `no-ack` after 10 virtual seconds | handover 1; v0.2.0 A2 | `fake_delivery.rs` |
| No live subscription for the topic: `no receiver`; a queued message stays queued, retried on subscribe, on connect and every 60 s | v0.2.0 A2 | `fake_v020.rs` |
| Receiver dedup of message ids per peer (last 1024, 10 minutes), still acknowledged | v0.2.0 A7 | `fake_v020.rs` |
| Queue: in order on reconnect, `Delivered` events (with `topic`), `Expired` events (with `topic`) on ttl (default 86400, max 604800); a queued message to a refused topic ends `Expired` with the reason `topic not available` | handover 1, queue; v0.2.0 A2 | `fake_queue.rs` |
| A queued message the receiver cannot take yet (no receiver, rate limited) stays at its place: nothing overtakes it, retried every 60 s; never flushed to a peer without `app.messages` (kept until it has the feature or the ttl ends) | v0.2.0 A2 | `fake_queue_flush.rs` |
| Caps 256 messages and 4 MiB per peer: `-32002` `queue-full`; `pending` and `cancel` (unknown id `-32602` `not-found`) | handover 1, queue | `fake_queue.rs` |
| Receiver rate limit 50 messages per second per peer across topics: `-32002` `rate-limited` | handover 1, v0.2.0 A2 | `fake_rate.rs` |
| Feature flag per node (`Missing`; peer events still flow), peers carry their `features` (A1), dropped and restored connection (`Lost`, then `Unavailable`) | handover 1; v0.2.0 A1 | `fake_features.rs` |
| Single-use pairing codes with a virtual-time lifetime; a daemon restart drops open pairings but keeps registered topics (daemon config) and queues | daemon pairing; v0.2.0 A2 | `fake_pairing.rs`, `fake_features.rs` |

All timing is tokio virtual time (`#[tokio::test(start_paused = true)]`, `tokio::time::advance`).
The wait for a connection polls every 100 virtual milliseconds.

## Assumptions of the fake

- "All trusted" means every paired peer: pairing is the trust, whatever the role.
- Queued messages and registered topics survive a daemon restart.
- A rate-limited flush counts against the same per-peer window as a direct send.

## What the service does (`src/service/`)

JSON-RPC free: requests are methods of `Service` (`send`, `pair_start`, `pair_accept`,
`status`), and everything the sidecar tells core is a `Notification` on a bounded queue (256;
when the host is slow the newest is dropped and the count is logged at 1, 2, 4, 8, ...). The
connection loop (`start`, `stop`) runs: capability probe, local id, topics (only with app
messages), event subscription, snapshot of peer state, then events; after a loss the same
sequence starts again after 1, 2, 4, 8, 16, 30 s.

| Behaviour | Tests |
| :--- | :--- |
| `friend.send` is all-of: one task per unique transport, one result per entry in request order, a duplicate is sent once | `service_send.rs`: `send_delivers_to_every_transport_and_reports_each_one`, `all_of_not_any_of_sends_to_every_transport_even_after_the_first_delivery`, `duplicate_transports_are_sent_once_and_answered_once_per_entry`, `results_keep_request_order_when_sends_finish_out_of_order` |
| Without `ttlSeconds` a send never queues (`queue: false`, `connectTimeoutSeconds: 0`); with it the message is queued for an offline peer | `send_to_an_offline_peer_without_ttl_is_unreachable_and_nothing_is_queued`, `send_to_an_offline_peer_with_ttl_is_queued_with_that_ttl`, `send_with_ttl_to_an_online_peer_is_delivered` |
| Limits: ttl 1 to 604800, 46 KiB decoded (padded or unpadded base64), 32 transports; nothing is sent on a bad request | `ttl_zero_or_over_604800_is_a_bad_request`, `a_message_over_46_kib_is_too_large_and_never_sent`, `a_worst_case_46_kib_message_is_delivered_through_the_fake`, `more_than_32_transports_is_a_bad_request` |
| Topic by the peer's role, looked up on every send (one `peers` call): `full` or `admin` is `lapis.friends.own`, anything else `lapis.friends` | `a_restricted_friend_gets_the_friends_topic`, `a_full_peer_gets_the_own_topic`, `an_admin_peer_gets_the_own_topic`, `the_role_is_looked_up_on_every_send` |
| Every channel error is `unreachable`: foreign kind, invalid or unpaired id (nothing is sent), `-32003`, `-32005`, `-32002`; no app messages or no daemon likewise | `a_foreign_transport_kind_is_unreachable_without_a_send`, `an_invalid_or_unpaired_device_id_is_unreachable`, `p2p_32003_32005_and_32002_all_become_unreachable`, `without_app_messages_every_send_is_unreachable`, `with_the_daemon_down_every_send_is_unreachable` |
| The bytes are never read: they pass through the wrapper `{"v":1,"m":...}` | `message_bytes_pass_through_untouched_even_when_they_look_like_json` |
| The request is bounded by 45 s; transports are concurrent, so it takes the slowest one, not the sum; a send still pending at 45 s is `unreachable` | `a_slow_transport_does_not_delay_the_others_beyond_its_own_timeout`, `a_send_that_never_finishes_is_unreachable_after_45_seconds` |
| Pairing: `pair_start` ttl 1 to 604800; `pair_accept` gives `{p2p, inviter id}`; the new contact is `restricted` and uses the friends topic only; a wrong or used pairing is `friends.pair-rejected`; a down daemon is `friends.unavailable` | `service_pair.rs` (all six) |
| Startup registers `lapis.friends` (restricted, full, admin) and `lapis.friends.own` (full, admin) before it subscribes, only with app messages; a failure is retried 1, 2, 4 s | `service_start.rs`: `startup_registers_both_topics_with_the_right_roles`, `startup_without_app_messages_registers_nothing`, `a_topic_failure_is_retried_with_backoff_in_virtual_time` |
| `friend.transportIds` only when the local id is new; a lost connection never sends an empty set; a reconnect registers the topics again | `startup_sends_transport_ids_with_the_local_device_id`, `transport_ids_are_not_resent_when_unchanged_after_a_reconnect`, `transport_ids_change_when_the_daemon_identity_changes`, `transport_ids_are_never_emptied_by_a_lost_connection`, `a_lost_connection_reconnects_with_backoff_and_registers_the_topics_again` |
| Stopping leaves both topics registered (v0.2.0 A2); the subscription ends, so a sender gets `no receiver` | `stop_leaves_both_topics_registered_and_senders_get_no_receiver` |
| Receive: wrapper strict, decoded at most 46 KiB, topic one of the two, own topic only from a `full` or `admin` sender; anything else is dropped with a log line that has no content | `service_receive.rs`: `a_friends_topic_message_becomes_friend_received_with_the_same_bytes`, `an_own_topic_message_from_a_full_peer_is_forwarded`, `an_own_topic_message_from_a_restricted_peer_is_dropped`, `a_message_on_another_topic_is_ignored`, `data_that_is_not_the_wrapper_is_dropped`, `a_decoded_message_over_46_kib_is_dropped`, `the_transport_is_p2p_plus_the_senders_device_id`, `messages_keep_their_arrival_order`, `received_bytes_and_peer_names_are_never_logged` |
| A full notification queue drops the newest and logs a count | `a_full_notification_queue_drops_the_newest_and_logs_a_count` |
| `friend.peerSeen` scope (Q8): peers named in a send, received from or accepted by pairing, plus every `full` or `admin` peer; a snapshot at each session start, then only changes; `lastSeenAtMs` absent unless the channel supplies it | `service_seen.rs` (all nine), `a_received_message_adds_the_sender_to_the_peer_seen_scope` |
| Status `{daemon, appMessages, problem?}`; problems `p2p.app-messages-missing`, `p2p.daemon-not-configured`, `p2p.daemon-unavailable`, `p2p.topics-failed`; `statusChanged` once per change | `service_status.rs` (all seven) |

The send path never reports a network failure as an error: only a bad request, an oversized
message or a pairing failure is an error. The contract's open question (Q4) is decided here:
the role is the only signal the sidecar has, so the topic follows the peer's role.
