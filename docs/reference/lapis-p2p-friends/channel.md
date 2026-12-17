# `lapis-p2p-friends` channel seam and the fake

The sidecar is generic over two traits (`src/channel/mod.rs`): `AppChannel` (local id,
capability probe, peers, `role_snapshot` and `remove_peer_if`, `queued_ids` and `cancel_queued`, typed topic
registration, `send`, `subscribe`) and `Pairing`
(`pair_start`, `pair_accept`). This page holds no template entries: it is prose, so
`just docs-check` reads nothing from it.

Specified by: the lapis-p2p handover "app messages" (section 1 and "Requested by P9-ext-01")
and the lapis-p2p v0.2.0 contract (A1 peer features, A2 app messages, A7 error reasons), by
name, not copied.

## The two implementations

- `FakeNode` (`src/fake/`, cargo feature `fake`): everything, from the texts above.
- `DaemonChannel` (`src/daemon/`): the real part that exists in today's daemon: local id,
  capability probe, peers with role, online state and features, the config-version check and
  removal (lapis-p2p v0.2.0 A6), peer events, reconnect and the real pairing. Its app methods are gated stubs (`set_topic` and `remove_topic` answer
  `Missing`, or `Unsupported` when the daemon does list `app.messages` (it has the feature, this
  client cannot use it yet); `send` answers `Unavailable`; `queued_ids` and `cancel_queued` answer like `set_topic`) and never call the daemon for app messages. Its
  `subscribe` gives peer and pairing events only (`pair.succeeded` is `ChannelEvent::Paired`). See [daemon.md](daemon.md).

Both are tested on the same traits; `tests/daemon_*.rs` use a scripted `Daemon`, never a
socket or a pipe.

## When the real app channel arrives (A2)

Only `src/daemon/app.rs` and `events.rs` change: `v1.app.topics.set {topic, roles}`,
`v1.app.topics.remove {topic}`, `v1.app.send {peer, topic, data, queue?, ttlSeconds?,
connectTimeoutSeconds?}`, and a subscription to the `app.*` events. `v1.events.subscribe` must
leave the `topics` member out when the filter is empty (never send an empty list); `error.data.reason`
maps through `SendError::from_reason`. `peers.Status.lastSeenAt` goes into
`PeerInfo::last_seen_at_ms`.

## Check and remove

`role_snapshot` gives `RoleSnapshot { version, roles }`, the role of every paired peer and the
config version they were read from. `remove_peer_if(peer, version)` removes only while the
config is still at that version. `RemoveError` is `Stale`, `NotFound`, `Unsupported` (no config
versions), `Unavailable` or `Failed` (only the code is ever shown). The seam has no removal
without a version.

## Queued messages and removal

`queued_ids(peer)` gives the ids of this device's messages still queued for `peer` on the two
friends topics (`Missing` or `Unsupported` without a usable app channel, which the service reads as
"none"). `cancel_queued(id)` takes one out of the queue; an id that is not queued is `Ok`.
A removed peer gets no connection, so its queue would only expire: `friend.forgetPeer` with
`cause: remove` holds the removal back while ids are queued, and with `block` cancels them and
removes at once (see [methods.md](methods.md#friendforgetpeer)). A removal, or a read it needs,
that fails leaves a record that is retried. While there is a record the service sends nothing to
the peer and drops what arrives from it: the seam has no way to refuse a message already handed to
the subscription.
`ChannelEvent::Paired(peer)` says that a pairing with this device succeeded and ends the record
of that peer. The daemon refuses to accept an invite of a device it still trusts, so
`friend.pairAccept` makes an unfinished removal of the inviter before it pairs.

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
| Config versions: every peer edit of a node changes its version (16 hex); `remove_peer_if` removes only at the current one; `set_config_cas(node, false)` gives `Unsupported` | v0.2.0 A6 | `fake_forget.rs` |
| `race_next_remove(owner, peer, edit)`: one queued edit (role, unpair, another peer) lands at the start of each following `remove_peer_if`, after the role was read | for the race tests | `service_forget_races.rs` |
| A queue is never flushed to a peer the sender no longer trusts; the message ends `Expired` at its ttl | lapis-p2p: a removed peer gets no connection | `fake_forget.rs` |
| `queued_ids` lists the queue of one peer (`Missing` without app messages); `pair_accept` emits `Paired` to both sides | handover 1, queue and pairing | `service_forget_deferred.rs` |
| `cancel_queued` takes one message out of the queue; an unknown id is `Ok` | handover 1, queue | `fake_forget.rs` |
| Pairing codes are `lapis://pair` invites naming the inviter; accepting one of a device that is still trusted is refused (`Failed`) and leaves it usable | lapis-p2p `pairing.Manager.Accept` (`ErrAlreadyPaired`) | `fake_pairing.rs` |
| Single-use pairing codes with a virtual-time lifetime; a daemon restart drops open pairings but keeps registered topics (daemon config) and queues | daemon pairing; v0.2.0 A2 | `fake_pairing.rs`, `fake_features.rs` |

All timing is tokio virtual time (`#[tokio::test(start_paused = true)]`, `tokio::time::advance`).
The wait for a connection polls every 100 virtual milliseconds.

## Assumptions of the fake

- "All trusted" means every paired peer: pairing is the trust, whatever the role.
- Queued messages and registered topics survive a daemon restart.
- A rate-limited flush counts against the same per-peer window as a direct send.

## What the service does (`src/service/`)

JSON-RPC free: requests are methods of `Service` (`send`, `pair_start`, `pair_accept`,
`forget_peer`, `status`), and everything the sidecar tells core is a `Notification` on a bounded queue (256;
when the host is slow the newest is dropped and the count is logged at 1, 2, 4, 8, ...). The
connection loop (`start`, `stop`) runs: capability probe, local id, topics (only with app
messages), event subscription, snapshot of peer state, then events; after a loss the same
sequence starts again after 1, 2, 4, 8, 16, 30 s.

| Behaviour | Tests |
| :--- | :--- |
| `friend.send` is all-of: one task per unique transport, one result per entry in request order, a duplicate is sent once | `service_send.rs`: `send_delivers_to_every_transport_and_reports_each_one`, `all_of_not_any_of_sends_to_every_transport_even_after_the_first_delivery`; `service_send_edges.rs`: `duplicate_transports_are_sent_once_and_answered_once_per_entry`, `results_keep_request_order_when_sends_finish_out_of_order` |
| Without `ttlSeconds` a send never queues (`queue: false`, `connectTimeoutSeconds: 0`); with it the message is queued for an offline peer | `service_send.rs`: `send_to_an_offline_peer_without_ttl_is_unreachable_and_nothing_is_queued`, `send_to_an_offline_peer_with_ttl_is_queued_with_that_ttl`, `send_with_ttl_to_an_online_peer_is_delivered`; `service_send_modes.rs` (a spy records the mode that reaches the channel): `a_send_without_ttl_is_direct_and_never_waits_for_a_connection`, `a_send_with_ttl_queues_with_that_ttl_and_never_waits_for_a_connection` |
| Limits: ttl 1 to 604800, 46 KiB decoded (padded or unpadded base64), 32 transports; nothing is sent on a bad request | `service_send.rs`: `ttl_zero_or_over_604800_is_a_bad_request`, `a_message_over_46_kib_is_too_large_and_never_sent`, `a_worst_case_46_kib_message_is_delivered_through_the_fake`; `service_send_edges.rs`: `more_than_32_transports_is_a_bad_request` |
| Topic by the request's `scope`: `friend` is `lapis.friends` for any role; `own` is `lapis.friends.own`, only to a peer that is `full` or `admin` in the peer list read for this request (one `peers` call), else `unreachable` with no send and one log line per request | `service_send_scope.rs`: `friend_scope_uses_the_friends_topic_for_a_restricted_peer`, `friend_scope_uses_the_friends_topic_for_a_full_peer`, `own_scope_uses_the_own_topic_for_a_full_peer`, `own_scope_uses_the_own_topic_for_an_admin_peer`, `own_scope_to_a_restricted_peer_is_unreachable_and_nothing_is_sent`, `own_scope_to_an_unknown_role_is_unreachable_and_nothing_is_sent`, `own_scope_mixed_transports_answer_each_in_order`, `a_role_lowered_from_full_to_restricted_applies_to_the_next_own_send`; `wire_friend.rs`: `send_without_scope_is_32602_bad_request_and_nothing_is_sent`, `send_with_an_unknown_scope_is_32602_bad_request` |
| Every channel error is `unreachable`: foreign kind, invalid or unpaired id (nothing is sent), `-32003`, `-32005`, `-32002`; no app messages or no daemon likewise | `service_send_edges.rs`: `a_foreign_transport_kind_is_unreachable_without_a_send`, `an_invalid_or_unpaired_device_id_is_unreachable`, `p2p_32003_32005_and_32002_all_become_unreachable`, `without_app_messages_every_send_is_unreachable`, `with_the_daemon_down_every_send_is_unreachable` |
| The bytes are never read: they pass through the wrapper `{"v":1,"m":...}` | `service_send_edges.rs`: `message_bytes_pass_through_untouched_even_when_they_look_like_json` |
| The request is bounded by 45 s; transports are concurrent, so it takes the slowest one, not the sum; a send still pending at 45 s is `unreachable` | `service_send_edges.rs`: `a_slow_transport_does_not_delay_the_others_beyond_its_own_timeout`, `a_send_that_never_finishes_is_unreachable_after_45_seconds`; `service_send_modes.rs`: `transports_run_in_parallel_not_one_after_the_other` (two 30 s transports finish in about 30 s) |
| Pairing: `pair_start` ttl 1 to 604800; `pair_accept` gives `{p2p, inviter id}`; the new contact is `restricted` and uses the friends topic only; a wrong or used pairing is `friends.pair-rejected`; a down daemon is `friends.unavailable` | `service_pair.rs` (all six) |
| `friend.forgetPeer` removes only a peer whose role is exactly `restricted`; anything else is `removed: false`; a daemon without config versions removes nothing and answers `friends.unavailable`; a removed peer leaves the `peerSeen` scope, with one offline report if it was online | `service_forget.rs`; `daemon_forget.rs`; `wire_forget.rs`; `service_seen_reconcile.rs`: `a_forgotten_online_peer_is_reported_offline_once` |
| The check and the removal are one step: an edit in between is `Stale` and the role is read again (3 tries); forgets and `pair_accept` run one at a time | `service_forget_races.rs` |
| Every failure that may leave the peer trusted answers `friends.unavailable` and is retried after 5, 30, 60, 300, 900, 1800 s and at each session start, until removed, gone or not `restricted`; a new pairing ends a `remove` only | `service_forget_retry.rs` |
| A removal is held back while messages are queued for the peer, and made by the same check once they are delivered, expired or cancelled; a role change or a new pairing ends it; over the caps the peer is removed at once | `service_forget_deferred.rs` |
| `cause: block` (also no cause) cancels the queued messages and removes at once, never `deferred`; a failed cancel does not stop it, and a retry cancels again | `service_forget_block.rs`; `wire_forget.rs` |
| While a record exists nothing is sent or queued to the peer, its messages do not reach core and it gets no `peerSeen` except an owed offline report, until it is removed (a new pairing lifts a `remove` only) | `service_forget_pending.rs`; `service_seen_reconcile.rs`: `a_blocked_pending_peer_that_disconnects_is_reported_offline`, `a_held_back_peer_is_offline_after_a_loss_and_not_online_again_while_pending` |
| A forget is recorded as its line is read: `$/cancel`, `shutdown`, the slot queue, `friends.busy`, the peer lock or a daemon read lose nothing | `wire_forget_drop.rs` |
| Accepting the invite of a peer with a record removes it first (restricted only), or answers `friends.unavailable` and keeps the record; a retry of a `remove` that learns of a new pairing removes nothing; pairing never ends a `block` | `service_forget_repair.rs`; `service_forget_pairing.rs` |
| Records are retried although the topics or the subscription are refused | `service_forget_sessions.rs` |
| Records survive a restart; the store is replaced atomically, a corrupt or oversize one is set aside, at most 1024 records are loaded, and a cancel that could not be written is written later | `service_forget_restart.rs`; `forget_store.rs`; `service_forget_store_safety.rs` |
| A constant stream of events starves neither rechecks, retries nor the state re-send | `service_event_fairness.rs` |
| Startup registers `lapis.friends` (restricted, full, admin) and `lapis.friends.own` (full, admin) before it subscribes, only with app messages; a failure is retried 1, 2, 4 s | `service_start.rs`: `startup_registers_both_topics_with_the_right_roles`, `startup_without_app_messages_registers_nothing`, `a_topic_failure_is_retried_with_backoff_in_virtual_time` |
| `friend.transportIds` only when the local id is new; a lost connection never sends an empty set; a reconnect registers the topics again | `service_start.rs`: `startup_sends_transport_ids_with_the_local_device_id`, `transport_ids_are_not_resent_when_unchanged_after_a_reconnect`, `transport_ids_change_when_the_daemon_identity_changes`, `transport_ids_are_never_emptied_by_a_lost_connection`, `a_lost_connection_reconnects_with_backoff_and_registers_the_topics_again` |
| Stopping leaves both topics registered (v0.2.0 A2); the subscription ends, so a sender gets `no receiver` | `service_start.rs`: `stop_leaves_both_topics_registered_and_senders_get_no_receiver` |
| Receive: wrapper strict, decoded at most 46 KiB, topic one of the two, own topic only from a `full` or `admin` sender; anything else is dropped with a log line that has no content | `service_receive.rs`: `a_friends_topic_message_becomes_friend_received_with_the_same_bytes`, `an_own_topic_message_from_a_full_peer_is_forwarded`, `an_own_topic_message_from_a_restricted_peer_is_dropped`, `a_message_on_another_topic_is_ignored`, `data_that_is_not_the_wrapper_is_dropped`, `a_decoded_message_over_46_kib_is_dropped`, `the_transport_is_p2p_plus_the_senders_device_id`, `messages_keep_their_arrival_order`, `received_bytes_and_peer_names_are_never_logged` |
| A full notification queue drops the newest and logs a count | `service_receive.rs`: `a_full_notification_queue_drops_the_newest_and_logs_a_count` |
| `friend.peerSeen` scope: every connected peer at each session start and on connect; offline ones only if named in a send, received from, accepted by pairing, `full` or `admin`, or reported before; online never for a pending or removed peer; then only changes; no peer stays reported online after a loss, a stop, a removal or a list without it; `lastSeenAtMs` absent unless the channel supplies it | `service_seen.rs`, `service_seen_start.rs`, `service_seen_loss.rs`, `service_seen_reconcile.rs`, `daemon_events.rs`, `wire_lifecycle.rs`: `shutdown_writes_the_offline_peer_reports_before_closing`, `a_received_message_adds_the_sender_to_the_peer_seen_scope` |
| Status `{daemon, appMessages, problem?}`; problems `p2p.app-messages-missing`, `p2p.daemon-not-configured`, `p2p.daemon-unavailable`, `p2p.topics-failed`; `statusChanged` once per change | `service_status.rs` (all seven); `daemon_events.rs`: `status_blames_the_client_not_the_daemon_when_the_feature_is_listed` |
| A full host queue loses no state: `friend.transportIds`, `statusChanged` and `friend.peerSeen` are recorded as sent only once queued and are sent again about a second later from the latest state | `service_backpressure.rs`: `a_full_host_queue_loses_neither_transport_ids_nor_status_nor_peer_seen`, `a_peer_state_that_found_no_room_is_reported_later` |
| A peer list that keeps failing is read again after 1, 2, 4, 8, 16, 32 and then every 60 s, logged at most once per 60 s with one recovery line, across sessions too (a read that finds the daemon unavailable follows the reconnect delays instead and adds no other log line); a full host queue is still resent after a second | `service_peer_reads.rs`: `a_failing_peer_list_read_backs_off_exponentially_up_to_60_seconds`, `a_failing_peer_list_logs_the_first_failure_then_at_most_once_a_minute`, `a_recovered_peer_list_logs_recovery_once_and_the_backoff_starts_over`, `a_peer_list_that_stays_unavailable_across_reconnects_logs_once_a_minute_and_recovery_once`, `a_full_host_queue_is_still_resent_after_a_second_while_the_peer_list_is_backing_off` |
| A daemon that is not usable is logged once, then at most once per 60 s across reconnects, with one recovery line once a session is live and has read the peers | `service_daemon_log.rs`: `a_daemon_that_is_not_running_logs_once_then_at_most_once_a_minute`, `a_daemon_that_comes_back_logs_recovery_once_and_a_later_outage_logs_at_once` |
| The reconnect backoff is 1, 2, 4, 8, 16 and then 30 s for ever | `service_start.rs`: `the_backoff_between_attempts_is_capped_at_30_seconds` |
| Real channel, today's daemon: `config.changed` re-reads the peers (today's daemon has no `peer.added`/`removed`/`updated`); a daemon that lists `app.messages` is answered `Unsupported` (status problem `p2p.app-messages-unsupported-client`, not `p2p.app-messages-missing`); dropping the event stream closes the reader thread's connection within about 100 ms | `daemon_events.rs` |
| Real pairing: a failed peer-list read is retried once and never treated as "everyone is new"; a `deviceId` in the result needs no list | `daemon_pairing.rs`: `pair_accept_retries_a_failed_peer_list_once`, `pair_accept_does_not_treat_every_peer_as_new_when_the_list_stays_unreadable`, `pair_accept_with_a_device_id_in_the_result_needs_no_peer_list` |
| The wire: initialize, refusals, framing, shutdown (topics stay), the six requests, in-flight limit and cancel, every notification as one line | `wire_lifecycle.rs`, `wire_friend.rs`, `wire_forget.rs`, `wire_notifications.rs`, `binary.rs` (the real process, no daemon) |
| Provisional contract fixtures and their replay | `contract_fixtures.rs`, `contract_replay.rs` |

The send path never reports a network failure as an error: only a bad request, an oversized
message or a pairing failure is an error. The contract's open question (Q4) is settled by the
`scope` of `friend.send`: the topic follows the scope, and the peer's role only decides whether
own content may be sent to it at all.

## Replace when real

The checklist for the day a lapis-core release adds `friends` and its fixtures (P9-core-03;
v0.1.0-beta.11, the current pin, has neither) and lapis-p2p ships `app.messages`
(`v1.app.*`, typed `v1.app.topics.*`, roles semantics, immediate nack, the capability feature).
Nothing merges to `dev` before both.

The lapis-p2p side, in this crate:

- [ ] `src/daemon/app.rs` only: `set_topic` (`v1.app.topics.set {topic, roles}`), `remove_topic`
  (`v1.app.topics.remove {topic}`), `send` (`v1.app.send {peer, topic, data, queue?, ttlSeconds?,
  connectTimeoutSeconds?}` giving `{id, state}`; map `-32003`, `-32005`, `-32002`, `-32602` and
  `error.data.reason` to `SendError`), and the `v1.app.*` literals. Drop `ChannelError::Unsupported`
  and the status problem `p2p.app-messages-unsupported-client` with it.
- [ ] `src/daemon/events.rs`: when the daemon has `app.messages`, subscribe to `app.message` (with
  the `topics` filter `[lapis.friends, lapis.friends.own]`), `app.delivered`, `app.expired` and
  `app.denied` and map them to `ChannelEvent`. **Omit the `topics` member of
  `v1.events.subscribe` when the filter is empty, and when the daemon lacks `app.messages`**
  (never send an empty list).
- [ ] `src/daemon/app.rs`: `queued_ids` becomes `v1.app.pending {peer}` giving the queued ids, filtered
  to the topics `lapis.friends` and `lapis.friends.own` (other apps share the queue), and
  `cancel_queued` becomes `v1.app.cancel {id}` with an unknown id as `Ok` (until then a daemon with
  app messages has nothing of ours queued).
- [ ] If lapis-p2p adds a way to refuse (nack or deny) a received message, use it for the messages
  of a peer whose forget is not finished (today they are acknowledged and dropped).
- [ ] `src/daemon/peers.rs`: read `peers.Status.lastSeenAt` into `PeerInfo::last_seen_at_ms`.
- [ ] `src/daemon/pairing.rs`: send `intent: contact` once the pairing-intent capability exists
  (strict decoding refuses it before).
- [ ] Docs: [daemon.md](daemon.md) gets the `v1.app.*` entries with Since set; this checklist is
  ticked.

Tests to add or move:

- [ ] Make `tests/fake_delivery.rs`, `fake_queue.rs` and `fake_rate.rs` generic over a small `Rig`
  trait so the same scenarios (the handover acceptance tests 1 to 5) also run against a real
  two-daemon setup as `#[ignore]` live tests (daemon path from an environment variable, never
  hardcoded). Where the fake differs from the real daemon, fix the fake, not the scenario.
- [ ] Re-answer Q10 (a) to (e) with the real behaviour: rate-limit surfacing, subscribe patterns,
  topic lifetime, the `pair.accept` result.

The lapis-core side:

- [ ] Bump every lapis-core pin to that release (crates, workflows, docs) and re-vendor all of
  `fixtures/core` with the blob hashes in its README.
- [ ] Vendor core's friend fixtures into `fixtures/core/sidecar/friends/`, delete
  `fixtures/p2p-friends/contract/`, shrink `FILES` in `tests/contract_fixtures.rs` (the test
  `no_core_friend_fixtures_are_vendored_yet` fails the moment both exist), re-key the setup
  table in `tests/support/setup.rs` by core's file names, keep the replay test
  pointed at the new folder, and reconcile any shape differences in `src/contract/` and the
  Q-answers (sidecar kind, transport kind, base64, status, error codes, send time limit).
- [ ] Flip `friends_permission_is_unknown_to_core_beta11` in `tests/manifest.rs` into "the host
  reads the templates" with `Permission::Friends`, and run `ExtensionManifest::validate` on the
  real templates.
- [ ] Release wiring: `packaging/stage.ps1` and `stage.sh` (ValidateSet, case lists), the
  `justfile` package and stage lists, the `package-check.yml` matrix, `release.yml` (tag prefix
  `lapis-p2p-friends-v*` before `lapis-p2p-v*`), check that `lapis-extpack` accepts the permission,
  version bump if needed. The user adds the tag rules to the release environment.
- [ ] The status problem `p2p.app-messages-missing` stays for old daemons but must never appear
  against a daemon that has the feature.
- [ ] Then merge `feat/p9-ext-01-friends` to `dev` (Planner, Worker, Auditor again for the
  real-channel phase).
