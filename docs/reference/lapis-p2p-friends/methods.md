# `lapis-p2p-friends` methods and notifications

The `Service` sidecar protocol v1 (lapis-extension-sidecar.md, "Long-lived sidecars (Service)"):
JSON-RPC 2.0 over stdin and stdout, one object per line, at most 1 MiB per incoming line. The
sidecar sends no requests of its own. The `friend.*` shapes come from the contract
`p9-identity-friends` (lapis-program), which core v0.1.0-beta.10 does not yet publish: they are
provisional until core v0.1.0-beta.11 (see [README.md](README.md)). Source: `src/wire.rs`, the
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

**Example** `{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":1,"kind":"Service","deviceId":"9e2a0000-0000-4000-8000-000000000001","engineVersion":"0.1.0-beta.10","hostParams":{}}}` answers `{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}`.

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

**Params** `{userId, transportIds: [{kind, id}], message, ttlSeconds?}`. `message` is base64 (standard alphabet, padded or not) of at most 46 KiB (47104 decoded bytes: the cap is on bytes, never on the text length). At most 32 transports; `kind` matches `^[a-z][a-z0-9.-]{0,31}$`, `id` is 1 to 128 bytes. `ttlSeconds` is 1 to 604800. `userId` is core's and unused.

**Result** `{results: [{transport, state}]}`: one entry per entry of `transportIds`, in request order (a transport named twice is sent once and answered twice). `state` is `delivered` (acknowledged by the peer), `queued` (kept for an offline peer; only with `ttlSeconds`) or `unreachable`. All of the transports are tried at once; a send never fails for network reasons: every p2p error, a peer that is not paired, a transport kind this sidecar does not serve and a missing app channel are `unreachable`.

**Errors** [`-32602`](errors.md#-32602) with `friends.bad-request` for malformed params, a `ttlSeconds` out of range, bad base64 or a malformed transport; [`-32000`](errors.md#-32000) with `friends.too-large` for a message over 46 KiB (nothing is sent).

**Events** n/a

**Example** `{"jsonrpc":"2.0","id":3,"method":"friend.send","params":{"userId":"u1","transportIds":[{"kind":"p2p","id":"FRIEND-0002"}],"message":"aGVsbG8="}}` answers `{"jsonrpc":"2.0","id":3,"result":{"results":[{"transport":{"kind":"p2p","id":"FRIEND-0002"},"state":"delivered"}]}}`.

**Notes** Without `ttlSeconds` the message is sent directly (never queued, `connectTimeoutSeconds` 0: no waiting for a connection); with it, queued for that long. The topic is `lapis.friends.own` when the peer's role is `full` or `admin`, else `lapis.friends` (decision Q4). The request is answered within 45 s (`SEND_DEADLINE`, decision Q11): a transport still pending then is `unreachable`. Cancelling with `$/cancel` drops the answer.

### `friend.pairStart`

**Since** 0.1.0-beta.1

**Params** `{ttlSeconds}`, 1 to 604800.

**Result** `{pairing}`: the text of a single-use invite (`v1.pair.start` in `invite` mode, a `lapis://pair` URI that works across networks) that core embeds, opaque, in its own invite. At most 2048 bytes.

**Errors** [`-32602`](errors.md#-32602) (`friends.bad-request`); [`-32000`](errors.md#-32000) with `friends.unavailable` (the daemon is not reachable, retryable) or `friends.pair-failed`.

**Events** n/a

**Example** `{"jsonrpc":"2.0","id":4,"method":"friend.pairStart","params":{"ttlSeconds":600}}` answers `{"jsonrpc":"2.0","id":4,"result":{"pairing":"lapis://pair?v=1&id=..."}}`.

**Notes** No `intent` is sent: today's daemon decodes strictly and refuses it; pairing is restricted, which equals a contact.

### `friend.pairAccept`

**Since** 0.1.0-beta.1

**Params** `{pairing}`, 1 to 2048 bytes (surrounding whitespace is trimmed).

**Result** `{transport: {kind: "p2p", id}}` with the full device id of the device that invited. That device joins the `friend.peerSeen` scope.

**Errors** [`-32602`](errors.md#-32602) (`friends.bad-request`); [`-32000`](errors.md#-32000) with `friends.pair-rejected` (wrong, expired or used pairing), `friends.unavailable` (daemon down, retryable) or `friends.pair-failed` (paired, but the daemon did not say with which device and the peer list could not tell).

**Events** [`friend.peerSeen`](#friendpeerseen) for the new contact.

**Example** `{"jsonrpc":"2.0","id":5,"method":"friend.pairAccept","params":{"pairing":"lapis://pair?v=1&id=..."}}` answers `{"jsonrpc":"2.0","id":5,"result":{"transport":{"kind":"p2p","id":"OTHER-0005"}}}`.

**Notes** The device id comes from the `v1.pair.accept` result (lapis-p2p v0.2.0 section 11.7: `peers.Status`). Against today's daemon, which answers none, the peer list read before and after decides (each read retried once; if the list cannot be read the call fails rather than guess).

## Notifications from core

### `shutdown`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** n/a

**Events** `serve()` stops the service and returns; the process exits 0 within 10 s.

**Example** `{"jsonrpc":"2.0","method":"shutdown"}`

**Notes** The registered topics stay (lapis-p2p v0.2.0 A2): a peer that sends while this sidecar is down is nacked `no receiver`, which is what tells it. End of input does the same.

### `$/cancel`

**Since** 0.1.0-beta.1

**Params** `{id}`, the id of a request in flight.

**Result** n/a

**Errors** n/a

**Events** The answer of that request is dropped (it may still run to its end on the daemon). An unknown id is ignored.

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

**Notes** Sent for an app message on `lapis.friends` or `lapis.friends.own` whose data is exactly the wrapper `{"v":1,"m":"<base64>"}` within 46 KiB; on the own topic the sender must hold role `full` or `admin`. Anything else is dropped with a log line that never carries content. When core is slow and 256 notifications wait, the newest is dropped and counted in a log line.

### `friend.peerSeen`

**Since** 0.1.0-beta.1

**Params** `{transport, online, lastSeenAtMs?}`. `lastSeenAtMs` is absent (never null) while the daemon reports no last-seen time.

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `{"jsonrpc":"2.0","method":"friend.peerSeen","params":{"transport":{"kind":"p2p","id":"OWN-0004"},"online":true}}`

**Notes** In scope: peers named in a send, received from or accepted through a pairing in this process life, and every peer whose role is `full` or `admin` (decision Q8). A snapshot of every in-scope peer follows each (re)connection; afterwards only changes, never a repeat. A change that found the host queue full is sent again about a second later from the latest state. The scope is refreshed when the daemon says `config.changed`.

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
