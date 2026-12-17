# `lapis-p2p-friends` methods and notifications

The `Service` sidecar protocol v1 (lapis-extension-sidecar.md, "Long-lived sidecars (Service)"):
JSON-RPC 2.0 over stdin and stdout, one object per line, at most 1 MiB per incoming line. The
sidecar sends no requests of its own. The `friend.*` shapes come from the contract
`p9-identity-friends` (lapis-program), which core v0.1.0-beta.11 does not yet publish: they are
provisional until core does (P9-core-03, see [README.md](README.md)). Source: `src/wire.rs`, the
shapes in `src/contract/`.

Requests run in spawned tasks, at most 8 at a time (`MAX_IN_FLIGHT`). Up to 64 more wait for a
slot (`MAX_WAITING`); a request that arrives when 8 run and 64 wait is refused at once with
[`friends.busy`](errors.md#friendsbusy) (retryable). Answers come in any order. Every `error` of a `friend.*` request has `data` `{code, retryable}` ([errors.md](errors.md)).
Core forwards at most 20 notifications per second from a sidecar and drops the rest. The sidecar
cannot see that drop: it only knows when its own queue to core (256 entries) was full, and sends
the latest state again then. Notifications are therefore best effort per burst; keep bursts short
(a snapshot of many peers at start is the case to watch). The sidecar's log lines never include the
daemon's own error text, which may hold device names: only a code or a fixed summary is logged,
and the `friends.pair-failed` message is a fixed sentence too.

Before `initialize` every request except `initialize` itself is refused with [`-32600`](errors.md#-32600).

## Requests from core

### `initialize`

**Since** 0.1.0-beta.1

**Params** `{protocolVersion, kind, deviceId, engineVersion, hostParams}` as in core's Service fixture. Every member and any unknown member is ignored; `hostParams` is never stored or logged. A `kind` other than `Service` only adds a stderr line.

**Result** `{protocolVersion: 1}`, always (the host decides whether it can talk to that). A second `initialize` is answered the same and starts nothing again.

**Errors** n/a

**Events** Starts the connection to the lapis-p2p daemon: [`friend.transportIds`](#friendtransportids), [`friend.peerSeen`](#friendpeerseen) and [`statusChanged`](#statuschanged) follow.

**Example** `{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":1,"kind":"Service","deviceId":"9e2a0000-0000-4000-8000-000000000001","engineVersion":"0.1.0-beta.11","hostParams":{}}}` answers `{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}`.

**Notes** The only code that knows what this sidecar reads from `initialize` is `src/wire/handshake.rs` (decision Q1: nothing). The sidecar kind (Service, `service.start` `open`) is the planner's reading of the contract and was asked of core; it provides `service:friends`, without which core does not list or start a `Service`.

### `status`

**Since** 0.1.0-beta.1

**Params** `{}` (ignored).

**Result** `{daemon, appMessages, problem?}`. `daemon` is `connected`, `disconnected` or `notConfigured`; `appMessages` is `available`, `missing` or `unknown`; `problem` is `{code, message}` with a `p2p.*` code ([errors.md](errors.md)) and a message for people that never holds message bytes or names. The same object is sent as `statusChanged` on every change.

**Errors** [`-32600`](errors.md#-32600) before `initialize`.

**Events** n/a

**Example** `{"jsonrpc":"2.0","id":2,"method":"status","params":{}}` answers `{"jsonrpc":"2.0","id":2,"result":{"daemon":"connected","appMessages":"missing","problem":{"code":"p2p.app-messages-missing","message":"the lapis-p2p daemon has no app messages; sends are unreachable"}}}`.

**Notes** Answers at once, also while the daemon is down (`disconnected`, `unknown`). The shape is the planner's choice (decision Q7); the contract names only the problem code `p2p.app-messages-missing`.

### `friend.send`

**Since** 0.1.0-beta.1

**Params** `{userId, transportIds: [{kind, id}], message, scope, ttlSeconds?}`. `scope` is required, `own` or `friend`: whose content the message is (core's choice; `own` is never sent, see Notes). `message` is base64 (standard alphabet, padded or not) of at most 46 KiB (47104 decoded bytes: the cap is on bytes, never on the text length). At most 32 transports; `kind` matches `^[a-z][a-z0-9.-]{0,31}$`, `id` is 1 to 128 bytes. `ttlSeconds` is 1 to 604800. `userId` is core's and unused.

**Result** `{results: [{transport, state}]}`: one entry per entry of `transportIds`, in request order (a transport named twice is sent once and answered twice). `state` is `delivered` (acknowledged by the peer), `queued` (kept for an offline peer; only with `ttlSeconds`) or `unreachable`. All of the transports are tried at once; a send never fails for network reasons: every p2p error, a peer that is not paired, a transport kind this sidecar does not serve and a missing app channel are `unreachable`, and so is every transport of an `own` message (nothing is sent).

**Errors** [`-32602`](errors.md#-32602) with `friends.bad-request` for malformed params, a missing or unknown `scope` (nothing is sent: there is no default), a `ttlSeconds` out of range, bad base64 or a malformed transport; [`-32000`](errors.md#-32000) with `friends.too-large` for a message over 46 KiB (nothing is sent).

**Events** n/a

**Example** `{"jsonrpc":"2.0","id":3,"method":"friend.send","params":{"userId":"u1","transportIds":[{"kind":"p2p","id":"FRIEND-0002"}],"message":"aGVsbG8=","scope":"friend"}}` answers `{"jsonrpc":"2.0","id":3,"result":{"results":[{"transport":{"kind":"p2p","id":"FRIEND-0002"},"state":"delivered"}]}}`.

**Notes** Without `ttlSeconds` the message is sent directly (never queued, `connectTimeoutSeconds` 0: no waiting for a connection); with it, queued for that long. A `friend` message goes on `lapis.friends` to a peer of any role. For `own` every transport is `unreachable` and nothing is sent or queued, whatever the transport. The request is answered within 45 s (`SEND_DEADLINE`, decision Q11): a transport still pending then is `unreachable`. Cancelling with `$/cancel` drops the answer. While a [`friend.forgetPeer`](#friendforgetpeer) of a peer is not finished its transport is `unreachable` with nothing sent or queued, and one log line per request says so.

### `friend.pairStart`

**Since** 0.1.0-beta.1

**Params** `{ttlSeconds}`, 1 to 604800.

**Result** `{pairing}`: the text of a single-use invite (`v1.pair.start` in `invite` mode, a `lapis://pair` URI that works across networks) that core embeds, opaque, in its own invite. At most 2048 bytes (UTF-8). A longer invite from the daemon is never returned or trimmed: its session is cancelled ([`v1.pair.cancel`](daemon.md#v1paircancel), best effort) and the request fails with `friends.pair-failed` (not retryable).

**Errors** [`-32602`](errors.md#-32602) (`friends.bad-request`); [`-32000`](errors.md#-32000) with `friends.unavailable` (the daemon is not reachable, retryable) or `friends.pair-failed`.

**Events** n/a

**Example** `{"jsonrpc":"2.0","id":4,"method":"friend.pairStart","params":{"ttlSeconds":600}}` answers `{"jsonrpc":"2.0","id":4,"result":{"pairing":"lapis://pair?v=1&id=..."}}`.

**Notes** No `intent` is sent: today's daemon decodes strictly and refuses it; pairing is restricted, which equals a contact.

### `friend.pairAccept`

**Since** 0.1.0-beta.1

**Params** `{pairing}`, 1 to 2048 bytes (surrounding whitespace is trimmed). Anything longer is `friends.bad-request`: it can never come from a valid `friend.pairStart`.

**Result** `{transport: {kind: "p2p", id}}` with the full device id of the device that invited. That device joins the `friend.peerSeen` scope.

**Errors** [`-32602`](errors.md#-32602) (`friends.bad-request`); [`-32000`](errors.md#-32000) with `friends.pair-rejected` (wrong, expired or used pairing), `friends.unavailable` (daemon down, or an unfinished forget of the inviter could not be made yet; retryable) or `friends.pair-failed` (the daemon refused, for example because it still trusts the inviter; or it paired but did not say with which device and the peer list could not tell).

**Events** [`friend.peerSeen`](#friendpeerseen) for the new contact.

**Example** `{"jsonrpc":"2.0","id":5,"method":"friend.pairAccept","params":{"pairing":"lapis://pair?v=1&id=..."}}` answers `{"jsonrpc":"2.0","id":5,"result":{"transport":{"kind":"p2p","id":"OTHER-0005"}}}`.

**Notes** The daemon refuses to pair a device it still trusts (`-32002`, "already paired", before it dials), and a peer with an unfinished [`friend.forgetPeer`](#friendforgetpeer) may still be trusted. So when the pairing is a `lapis://pair` invite whose `id` has a record, that peer is removed first by the same call (only exactly `restricted`), the record is dropped and then the invite is accepted. A `friend.forgetPeer` read after this request was read is not dropped with it: its record stays through the pairing, also when its own request was cancelled, and the new pairing is removed. If the removal cannot be made the request is `friends.unavailable`, the record stays and the invite is not used up. A peer that is `full` or `admin` is never removed: it loses its record and the daemon refuses the pairing. If the invite then turns out wrong or expired, the peer stays removed, as core had asked. Pairing itself never ends a record. A pairing without a device id (a short LAN code) changes no record; the daemon does not find a device it still trusts that way. The device id comes from the `v1.pair.accept` result (lapis-p2p v0.2.0 section 11.7: `peers.Status`). Against today's daemon, which answers none, the peer list read before and after decides (each read retried once; if the list cannot be read the call fails rather than guess).

### `friend.forgetPeer`

**Since** 0.1.0-beta.1

**Params** `{transport: {kind, id}, cause?}`. `transport` has the same shape and limits as in [`friend.send`](#friendsend). `cause` is `block` or `remove`; absent means `block`; `null` and any other value are refused. It is informational: both remove the peer at once. Unknown members are ignored.

**Result** `{removed}`. `removed: true` means this device stopped trusting that device now. It is `true` only when the role this device grants it is exactly `restricted`. `full`, `admin`, any other role name, a device that is not paired, a transport kind other than `p2p`, an id that is not a device id and this device's own id all answer `{removed: false}`, and nothing changes.

**Recorded first** Nothing depends on core asking again. As soon as a well-formed request line is read, before it waits for a slot, the lock or the daemon, its [record](#friendforgetpeer) is written. So [`$/cancel`](#cancel), [`shutdown`](#shutdown), a full queue (`friends.busy`) or a stopped sidecar lose nothing: what was not finished is [retried](#friendforgetpeer), also after a restart. The record is dropped when the peer is removed or turns out not to be a `restricted` contact. While a request is in flight no retry takes its record. Until the removal has been answered, nothing is sent to or taken from the device named, whatever it is. (A record is not written when 1024 are already kept, when the store cannot be written or without a data directory; see Store.)

**Errors** [`-32602`](errors.md#-32602) (`friends.bad-request`) for malformed params, a malformed transport or an unknown or `null` `cause`; [`-32000`](errors.md#-32000) with [`friends.unavailable`](errors.md#friendsunavailable), retryable, "not removed yet; the sidecar keeps retrying". That is every outcome that may leave the peer trusted: the daemon is not reachable, it refused the removal of a peer that is still `restricted`, it cannot remove by role, or the config that explains a refusal could not be read. It is never answered as `{removed: false}`, the log line has a code at most, and asking again is safe. Core reports it as `friends.transportFailed` with `{code: "friends.unavailable", retryable: true}`.

**Events** A removed peer leaves the scope. One [`friend.peerSeen`](#friendpeerseen) with `online: false` is sent for it if it was last reported online, also when the removal was retried; otherwise nothing.

**Example** `{"jsonrpc":"2.0","id":6,"method":"friend.forgetPeer","params":{"transport":{"kind":"p2p","id":"FRIEND-0002"}}}` answers `{"jsonrpc":"2.0","id":6,"result":{"removed":true}}`.

**Notes** The role check and the removal are one step in the daemon: [`v1.peers.remove`](daemon.md#v1peersremove) with `ifRole: "restricted"` (lapis-p2p v0.2.0), so a role raised in between is never removed. The daemon drops the messages still queued for the removed peer. There is no other way of removing: a lapis-p2p v0.1.0 daemon refuses `ifRole`, so nothing is removed there, the answer is `friends.unavailable`, a log line says that v0.2.0 is needed, and the removal is retried (every 30 minutes in the end) until the daemon is updated. It needs the daemon only, not app messages. `friend.forgetPeer` calls, `friend.pairAccept` and the looks at recorded removals run one at a time. Limits: whatever is `restricted` at the moment of the removal is removed, so a pairing that completes after it adds the device again; the removal is local (the other device still trusts this one). While a removal keeps failing there is no cancel of queued messages: the daemon may still deliver one that is already queued. If the daemon stops answering during the removal the request is `friends.unavailable` and the peer may or may not be gone; asking again is safe.

**While a forget is not finished** (a record exists, also after a restart) nothing is sent or queued to that peer ([`friend.send`](#friendsend) answers `unreachable`), its app messages are dropped before core with a log line that has no content, and no [`friend.peerSeen`](#friendpeerseen) is sent for it except one `online: false` if it was last reported online and is no longer connected (or is removed). A record is ended only by removing the peer or by finding nothing to remove (not paired, or not exactly `restricted`); a pairing never ends it. So if such a peer pairs again through our invite while its removal is still pending, it is removed. [`friend.pairAccept`](#friendpairaccept) of its invite removes it first. Limits: lapis-p2p v0.2.0 acknowledges a message when it is handed to a subscription, so the sender of a dropped message is not told (after the removal the daemon refuses it); a direct send already in flight when a forget lands may still arrive.

**Retry** A removal that failed keeps its record and is tried again through the same flow: after 5, 30, 60, 300, 900 and then every 1800 s (`RETRY_BACKOFF_SECONDS`), and at once whenever a session with the daemon starts (sidecar start, reconnect), where the delays start over. A session that cannot start because the daemon refuses the topics or the event subscription still retries: it looks at what is due at each attempt (they are at most 30 s apart), keeping the delays. It ends when the peer is removed, is gone or is no longer exactly `restricted`. A retry that finds another peer operation running waits 1 s. A steady stream of daemon events does not put retries off: after 32 events in a row (`MAX_EVENT_BURST`) they get a turn. On a lapis-p2p v0.1.0 daemon a removal cannot be made, so a record stays in force, also through a new pairing, until the daemon is updated.

**Store** `<LAPIS_EXTENSION_DATA_DIR>/friends/forget-pending.json`, `{"v":1,"peers":[{"deviceId":"..."}]}`, at most 1 MiB, replaced atomically as the request is read and read at start (the log says how many records were loaded). Other members of an entry, which older versions wrote, are ignored. A file that is not this shape, has another `v` or is larger is renamed `forget-pending.json.corrupt` and nothing is pending any more (those peers stay trusted; ask again). Entries with invalid device ids are dropped. At most 1024 records are kept (`MAX_RECORDS`): of more, the first by id are loaded and the log says how many were not (those peers stay trusted until core asks again). A failed removal that no longer fits is answered the same way, but not retried. If ending a record cannot be written, it is ended in memory, one log line says so and the write is tried again (every 60 s and when the sidecar stops); a sidecar killed while writes fail can read the old record once more, which at worst removes a friend and never keeps one trusted that was to be removed. Without a data directory ([`LAPIS_EXTENSION_DATA_DIR`](README.md#lapis_extension_data_dir)) the records are in memory only and a restart loses them.

## Notifications from core

### `shutdown`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** n/a

**Events** `serve()` stops the service and returns; the process exits 0 within 10 s.

**Example** `{"jsonrpc":"2.0","method":"shutdown"}`

**Notes** A [`friend.forgetPeer`](#friendforgetpeer) still in flight is dropped; its record is on disk and the next start makes it. The registered topics stay (lapis-p2p v0.2.0 A2): a peer that sends while this sidecar is down is nacked `no receiver`, which is what tells it. End of input does the same.

### `$/cancel`

**Since** 0.1.0-beta.1

**Params** `{id}`, the id of a request in flight.

**Result** n/a

**Errors** n/a

**Events** The answer of that request is dropped (it may still run to its end on the daemon). An unknown id is ignored. A cancelled [`friend.forgetPeer`](#friendforgetpeer) keeps its record and is retried.

**Example** `{"jsonrpc":"2.0","method":"$/cancel","params":{"id":3}}`

**Notes** Meant for a `friend.send` that waits on slow peers.

### `hostParamsChanged`

**Since** 0.1.0-beta.1

**Params** `{hostParams}`, ignored.

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `{"jsonrpc":"2.0","method":"hostParamsChanged","params":{"hostParams":{"language":"de-DE"}}}`

**Notes** Nothing in host params concerns this sidecar; they are never stored or logged.

## Notifications to core

### `friend.received`

**Since** 0.1.0-beta.1

**Params** `{transport: {kind: "p2p", id}, message}`: the peer's device id and the message bytes as padded standard base64. Nothing else.

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `{"jsonrpc":"2.0","method":"friend.received","params":{"transport":{"kind":"p2p","id":"FRIEND-0002"},"message":"aGVsbG8="}}`

**Notes** Sent for an app message on `lapis.friends` whose data is exactly the wrapper `{"v":1,"m":"<base64>"}` within 46 KiB; and no [`friend.forgetPeer`](#friendforgetpeer) of the sender may be unfinished. Anything else is dropped with a log line that never carries content. When core is slow and 256 notifications wait, the newest is dropped and counted in a log line.

### `friend.peerSeen`

**Since** 0.1.0-beta.1

**Params** `{transport, online, lastSeenAtMs?}`. `lastSeenAtMs` is absent (never null) while the daemon reports no last-seen time.

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `{"jsonrpc":"2.0","method":"friend.peerSeen","params":{"transport":{"kind":"p2p","id":"OWN-0004"},"online":true}}`

**Notes** Every connected trusted peer, whatever its role, is reported after each start and (re)connection with the daemon, and when it connects later. An offline peer is reported only if it is in scope: named in a send, received from or accepted through a pairing in this process life, or reported online before (so a peer that was online is reported offline when the daemon says it disconnected or a later peer list shows it offline, also after a demotion). No peer is left online with core: an offline report is sent for every peer last reported online when the daemon connection is lost (an event, a peer list call that finds the daemon unavailable, or a session that cannot start), when the service stops (`shutdown` or end of input; it waits at most 1 s for room), when the peer is removed by `friend.forgetPeer`, and when a peer list no longer names it (removed by any other way). These reports are sent also while a forget is not finished, and again about a second later while the connection is down if the host queue was full. What core was told is kept across sessions, so a peer already reported offline is not reported again by the next snapshot. A peer list that could not be read is read again after 1, 2, 4, 8, 16, 32 and then every 60 s; reads that daemon events ask for meanwhile do not move that schedule. A read that finds the daemon unavailable ends the session; the list is then read on each reconnect (1, 2, 4, 8, 16, then every 30 s). The first failure is logged, further ones at most once per 60 s, and the first successful read logs one recovery line, also across daemon sessions. A session that fails because the daemon is not usable is logged the same way: the first time, then at most once per 60 s, then one recovery line once a session is live and has read the peers; a later outage is logged at once. A device the daemon does not list is not added by an event, and a removed peer is not reported, also when an event or a peer list from before the removal arrives late. A peer whose [`friend.forgetPeer`](#friendforgetpeer) is not finished is neither added nor reported online (only the owed offline report is sent); if its record ends without a removal and it is connected, it is reported about a second later. A snapshot follows each (re)connection; afterwards only changes, never a repeat. A change that found the host queue full is sent again about a second later from the latest state. The scope is refreshed when the daemon says `config.changed`.

### `friend.transportIds`

**Since** 0.1.0-beta.1

**Params** `{ids: [{kind: "p2p", id}]}`: this device's id on the daemon.

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `{"jsonrpc":"2.0","method":"friend.transportIds","params":{"ids":[{"kind":"p2p","id":"ME-0001"}]}}`

**Notes** Sent when the id is new to core (first connection, or the daemon's identity changed), never empty, never repeated for a reconnect (decision Q9: core re-issues certificates on every change). A notification that found the host queue full is sent again.

### `statusChanged`

**Since** 0.1.0-beta.1

**Params** The [`status`](#status) object.

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `{"jsonrpc":"2.0","method":"statusChanged","params":{"daemon":"connected","appMessages":"available"}}`

**Notes** Sent once per change of the status, never for the same status twice.
