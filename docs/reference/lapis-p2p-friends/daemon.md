# `lapis-p2p-friends` daemon calls

The friends sidecar talks to the local lapis-p2p daemon through `lapis_p2p::daemon` (the
blocking client of the `lapis-p2p` crate, see [../lapis-p2p/daemon.md](../lapis-p2p/daemon.md)
for the transport: two connections, NDJSON JSON-RPC, 10 s per call). This page lists the calls
`src/daemon/` itself sends. The daemon decodes params strictly, so only the documented members
are sent and absent optionals are left out.

Calls made for this crate by `daemon::events::open_address`, which the opener in `main.rs`
uses: `v1.status` (checks the daemon and gives this device's own id, which must be a valid
device id) and `v1.events.subscribe` with the types `peer.*`, `pair.*`, `config.changed` and `events.dropped`
(`EVENT_TYPES`; today's daemon has no `peer.added`, `peer.removed` or `peer.updated`, so
`config.changed` is what tells the sidecar that roles or the peer list changed). They have entries in [../lapis-p2p/daemon.md](../lapis-p2p/daemon.md).

Every call runs on a blocking thread (`spawn_blocking`); an `Unavailable` answer drops the
connection so the next call opens it again. The app calls (`v1.app.*`) are not made yet, among them
the future `v1.app.pending {peer}` (the queued message ids) and `v1.app.cancel {id}`, both for
[`friend.forgetPeer`](methods.md#friendforgetpeer): see [channel.md](channel.md).

## Calls

### `v1.capabilities`

**Since** 0.1.0-beta.1

**Params** `{}`

**Result** Reads `features`: a list of names or of objects with a `name`. The daemon has app messages when `app.messages` is listed.

**Errors** A transport failure is [`ChannelError::Unavailable`] (the service reports [`p2p.daemon-unavailable`](errors.md#p2pdaemon-unavailable)). `-32601` (method not found) reads as "no app messages". Any other daemon error is `ChannelError::Failed`.

**Events** n/a

**Example** `{"jsonrpc":"2.0","id":2,"method":"v1.capabilities","params":{}}` → `{"result":{"features":[{"name":"app.messages","status":"stable"}]}}`

**Notes** The probe of `AppChannel::features`, made once per connection (and again on every start of the service); `friend.forgetPeer` uses it to tell that nothing can be queued. A failing probe is trouble, not an answer: it never reads as "missing". Without the feature the service registers no topics and every send is `unreachable` ([`p2p.app-messages-missing`](errors.md#p2papp-messages-missing)).

### `v1.peers.list`

**Since** 0.1.0-beta.1

**Params** `{}`

**Result** A list of `peers.Status`, bare or as `{"peers": [...]}`. Reads `deviceId`, `name`, `role`, `state` and `features`; the rest is ignored. An entry without a valid device id is skipped.

**Errors** As for `v1.capabilities`.

**Events** n/a

**Example** `{"jsonrpc":"2.0","id":3,"method":"v1.peers.list","params":{}}` → `{"result":[{"deviceId":"AAAA-0001","name":"Friend","role":"restricted","state":"connected-lan"}]}`

**Notes** `AppChannel::peers`. A peer is online in the states `connected-lan`, `connected-wan` and `relayed`. The role (`restricted`, `full`, `admin`) is what this device grants the peer and decides whether an `own`-scope message may be sent to it. `lastSeenAt` is not read yet (the daemon has none before v0.2.0).

### `v1.config.get`

**Since** 0.1.0-beta.1

**Params** `{"withVersion": true}`

**Result** `{version, value}`, both from one snapshot: `version` is 16 lowercase hex characters, `value` the whole config. Reads `deviceId` and `role` of each entry of `value.peers`; no `peers` means none. A restricted peer has no `role` member (or an empty one); any other value is not `restricted`.

**Errors** `-32602` (lapis-p2p v0.1.0 decodes strictly and refuses `withVersion`) and an answer without a config version mean the daemon cannot check and remove in one step: nothing is removed. A transport failure is [`friends.unavailable`](errors.md#friendsunavailable). Any other daemon error removes nothing (the code is logged). In each of these cases [`friend.forgetPeer`](methods.md#friendforgetpeer) answers `friends.unavailable` and retries.

**Events** n/a

**Example** `{"jsonrpc":"2.0","id":6,"method":"v1.config.get","params":{"withVersion":true}}` → `{"result":{"version":"0123456789abcdef","value":{"peers":[{"deviceId":"BBBB-0002"}]}}}`

**Notes** `AppChannel::role_snapshot`, the first half of [`friend.forgetPeer`](methods.md#friendforgetpeer). Nothing else of the config is kept or logged. Needs lapis-p2p v0.2.0 (A6).

### `v1.peers.remove`

**Since** 0.1.0-beta.1

**Params** `{"deviceId": "<id>", "ifVersion": "<version of v1.config.get>"}`. `ifVersion` is always sent.

**Result** Ignored (`{ok, configVersion}`).

**Errors** `-32002` (the config is no longer at `ifVersion`): the role is read again. `-32602` (no such peer): `removed: false`. A transport failure is `friends.unavailable`. Any other daemon error removes nothing. A failed removal is answered `friends.unavailable` and retried.

**Events** `config.changed` (and `peer.removed` in v0.2.0) on the events connection.

**Example** `{"jsonrpc":"2.0","id":7,"method":"v1.peers.remove","params":{"deviceId":"BBBB-0002","ifVersion":"0123456789abcdef"}}` → `{"result":{"ok":true,"configVersion":"fedcba9876543210"}}`

**Notes** `AppChannel::remove_peer_if`. The daemon reads an empty `ifVersion` as no check, so without a well-formed version no call is made. A removed peer is also dropped from the remembered `pair.succeeded` ids.

### `v1.pair.start`

**Since** 0.1.0-beta.1

**Params** `{"mode": "invite", "ttlSeconds": <1 to 604800>}`

**Result** An object with `uri` (the `lapis://pair` invite) or the text itself. An invite over 2048 bytes (an assumed limit of the invite payload), an empty one or none is [`friends.pair-failed`](errors.md#friendspair-failed); an oversize one is first cancelled with [`v1.pair.cancel`](#v1paircancel).

**Errors** `-32003` (networking is not running) and a transport failure are [`friends.unavailable`](errors.md#friendsunavailable); any other daemon error is `friends.pair-failed`.

**Events** The daemon later sends `pair.succeeded` when the invite is accepted.

**Example** `{"jsonrpc":"2.0","id":4,"method":"v1.pair.start","params":{"mode":"invite","ttlSeconds":900}}` → `{"result":{"sessionId":"...","mode":"invite","uri":"lapis://pair?v=1&..."}}`

**Notes** `Pairing::pair_start`. Invite mode works across networks (the URI snapshots the host's addresses); the LAN `code` mode is not used. No `intent` member is sent: the strict decoder refuses it until the daemon ships pairing intent. Pairings made today are `restricted`, which is a contact.

### `v1.pair.cancel`

**Since** 0.1.0-beta.1

**Params** `{"sessionId": "<from v1.pair.start>"}`

**Result** Ignored.

**Errors** Ignored: the call is best effort and `friend.pairStart` still answers [`friends.pair-failed`](errors.md#friendspair-failed).

**Events** n/a

**Example** `{"jsonrpc":"2.0","id":5,"method":"v1.pair.cancel","params":{"sessionId":"..."}}`

**Notes** Sent only when `v1.pair.start` gave an invite over 2048 bytes, so that no invite nobody can use stays open. Skipped when the result has no `sessionId`. The method exists in lapis-p2p v0.1.0 and later.

### `v1.pair.accept`

**Since** 0.1.0-beta.1

**Params** `{"code": "<the invite text>"}`

**Result** A `peers.Status` of the new peer; `deviceId` is the inviter's device id. When it is missing the new device is found in `v1.peers.list` (a `pair.succeeded` event picks among several new ones); more than one candidate and no event is [`friends.pair-failed`](errors.md#friendspair-failed).

**Errors** `-32004` (wrong, expired or used code) is [`friends.pair-rejected`](errors.md#friendspair-rejected); `-32003` and a transport failure are `friends.unavailable`; `-32002` (already paired), `-32602` and others are `friends.pair-failed`.

**Events** `pair.succeeded {deviceId}` on the events connection.

**Example** `{"jsonrpc":"2.0","id":5,"method":"v1.pair.accept","params":{"code":"lapis://pair?v=1&..."}}` → `{"result":{"deviceId":"BBBB-0002","role":"restricted"}}`

**Notes** `Pairing::pair_accept`. lapis-p2p v0.2.0 section 11.7 answers the open question: the result is `peers.Status` with `deviceId`. Today's daemon may answer less, so the fallbacks stay: the peer list is read before the call (a failed read is retried once) and after it, and the devices that are new decide (a `pair.succeeded` event picks among several). If the list before could not be read the call fails with `friends.pair-failed` rather than treat every peer as new, and an event alone is never trusted.
