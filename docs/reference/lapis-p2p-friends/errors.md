# `lapis-p2p-friends` errors

Every failure inside the sidecar is a `FriendsError { code, message }` (`src/error.rs`). Codes
are kebab-case because the sidecar protocol requires `data.code` to match
`^[a-z0-9][a-z0-9._-]{0,63}$`. Messages never contain message bytes, peer names or the daemon's own error text and are cut to
2 KiB. The `friends.*` codes are provisional: the agreed contract names none for the `friend.*`
requests, and core was asked to name them. The `p2p.*` codes are the `problem` codes of the
status object; they are never sent as request errors.

`ErrorCode::retryable` is true for `friends.unavailable`, `friends.busy`, `p2p.daemon-unavailable`
and `p2p.topics-failed` (daemon trouble and a full request queue only).

On the wire a `friend.*` request error is `{code, message, data: {code, retryable}}`: the JSON-RPC
code is `-32602` for `friends.bad-request` and `-32000` for every other `friends.*` code; the
protocol-level codes are the last four entries below. A `friend.send` never fails for network
reasons.

## Codes

### `friends.bad-request`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** Params the host sent are malformed: a missing or unknown `friend.send` `scope` (`own` or `friend`), a bad `ttlSeconds` (0 or over 604800), invalid base64, more than 32 transports, a transport with a malformed kind or an id over 128 bytes, a `friend.forgetPeer` `cause` that is not `block` or `remove` (`null` included). Retryable: no.

**Events** n/a

**Example** `{"code":"friends.bad-request","retryable":false}`

**Notes** `ErrorCode::BadRequest`. The data wrapper rules are in `src/contract/wrapper.rs` and `src/contract/limits.rs`. On the wire a malformed request is `-32602` with this code in `data`.

### `friends.too-large`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** A message whose decoded bytes exceed 46 KiB (47104). The cap is on decoded bytes, so padded and unpadded base64 behave the same; nothing is sent. Retryable: no.

**Events** n/a

**Example** `{"code":"friends.too-large","retryable":false}`

**Notes** `ErrorCode::TooLarge`; `MAX_MESSAGE_BYTES` in `src/contract/limits.rs`. The worst case still fits one 64 KiB app message with about 2.7 KiB spare.

### `friends.pair-failed`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** Pairing failed for a reason other than a rejected code (the daemon refused the call, or the answer was malformed or over 2048 bytes). Retryable: no.

**Events** n/a

**Example** `{"code":"friends.pair-failed","retryable":false}`

**Notes** `ErrorCode::PairFailed`. Provisional name, isolated in `src/error.rs`; core was asked to name the codes.

### `friends.pair-rejected`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** The pairing text is wrong, expired or already used. Retryable: no.

**Events** n/a

**Example** `{"code":"friends.pair-rejected","retryable":false}`

**Notes** `ErrorCode::PairRejected`, from `PairError::Rejected` (the daemon's `-32004`).

### `friends.unavailable`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** The daemon cannot be reached while pairing, or does not offer pairing. Also [`friend.forgetPeer`](methods.md#friendforgetpeer) when the peer could not be removed yet (daemon unreachable or refusing, config changing, no config versions, role or queue unreadable): the sidecar keeps retrying by itself, meanwhile sends nothing to the peer and drops its messages, and asking again is safe. Also [`friend.pairAccept`](methods.md#friendpairaccept) when an unfinished forget of the inviter could not be made yet. Retryable: yes.

**Events** n/a

**Example** `{"code":"friends.unavailable","retryable":true}`

**Notes** `ErrorCode::Unavailable`. A send never uses it: a send that cannot reach the daemon is `unreachable` in the result.

### `friends.busy`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** 8 requests are running and 64 more are waiting for a slot, so this one is refused at once and nothing was done, except that a [`friend.forgetPeer`](methods.md#friendforgetpeer) is recorded before and made later by the sidecar. Retry shortly. Retryable: yes.

**Events** n/a

**Example** `{"code":"friends.busy","retryable":true}`

**Notes** `ErrorCode::Busy`; the caps are `MAX_IN_FLIGHT` and `MAX_WAITING` in `src/wire/slots.rs`. Provisional name like the other `friends.*` codes. Only `friend.*` requests can get it; `status` and `initialize` are answered inline.

### `p2p.app-messages-missing`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** Status problem: the daemon predates app messages (`app.messages` is not among its capabilities). The sidecar registers no topic and every send is `unreachable`. Retryable: no.

**Events** n/a

**Example** `{"code":"p2p.app-messages-missing","message":"..."}` as the `problem` of `status`

**Notes** `ErrorCode::AppMessagesMissing`. Interim state until lapis-p2p ships app messages. The fix it asks for: update the lapis-p2p daemon (the p2p extension), because the daemon is the side that lacks the feature.

### `p2p.daemon-not-configured`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** Status problem: `LAPIS_EXTENSION_CONFIG` names no daemon control address. Retryable: no.

**Events** n/a

**Example** `{"code":"p2p.daemon-not-configured","message":"..."}` as the `problem` of `status`

**Notes** `ErrorCode::DaemonNotConfigured`.

### `p2p.daemon-unavailable`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** Status problem: the daemon is configured but cannot be reached; the sidecar retries with backoff. Retryable: yes.

**Events** n/a

**Example** `{"code":"p2p.daemon-unavailable","message":"..."}` as the `problem` of `status`

**Notes** `ErrorCode::DaemonUnavailable`. Cleared on the next successful connection. The name is the one `lapis-p2p` uses for the same condition.

### `p2p.topics-failed`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** Status problem: registering the two app topics failed; the sidecar retries with backoff (1, 2, 4 ... 30 s). Retryable: yes.

**Events** n/a

**Example** `{"code":"p2p.topics-failed","message":"..."}` as the `problem` of `status`

**Notes** `ErrorCode::TopicsFailed`. Cleared on the next success.

### `p2p.app-messages-unsupported-client`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** Status problem: the daemon lists `app.messages`, but this build of the sidecar cannot use it yet (the real app channel is not written). The sidecar registers no topic and every send is `unreachable`; peer state and pairing work. Retryable: no (a newer sidecar fixes it).

**Events** n/a

**Example** `{"code":"p2p.app-messages-unsupported-client","message":"..."}` as the `problem` of `status`, with `appMessages` `available`

**Notes** `ErrorCode::AppMessagesUnsupportedClient`; provisional, to be removed when `src/daemon/app.rs` is real ([channel.md](channel.md)); until then it is the honest answer. The fix it asks for: update this extension (`lapis-p2p-friends`), because the daemon already has the feature and this build cannot use it. It exists so the status never tells a user to update the daemon when the daemon is fine; the two codes are kept apart on purpose and both stay.

### `-32000`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** The JSON-RPC server error of a `friend.*` request, always with `data: {code, retryable}`: `friends.too-large`, `friends.pair-failed`, `friends.pair-rejected`, `friends.unavailable`, `friends.busy`.

**Events** n/a

**Example** `{"code":-32000,"message":"friends.too-large: message is 47105 bytes, the limit is 47104","data":{"code":"friends.too-large","retryable":false}}`

**Notes** `src/wire.rs` `SERVER_ERROR`; rendered in `src/wire/decode.rs`.

### `-32600`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** A request other than `initialize` arrived before `initialize` ("send initialize first"). No `data`.

**Events** n/a

**Example** `{"code":-32600,"message":"send initialize first"}`

**Notes** `src/wire.rs` `INVALID_REQUEST`.

### `-32601`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** Method not found: a request whose method is none of `initialize`, `status`, `friend.send`, `friend.pairStart`, `friend.pairAccept`, `friend.forgetPeer`. No `data`. Unknown notifications are ignored, never answered.

**Events** n/a

**Example** `{"code":-32601,"message":"method not found"}`

**Notes** `src/wire.rs` `METHOD_NOT_FOUND`; answered before initialize too.

### `-32602`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** Invalid params of a `friend.*` request, with `data.code` `friends.bad-request`: a missing or mistyped member, a `ttlSeconds` out of range, invalid base64, a malformed transport, a pairing of 0 or over 2048 bytes. The message never repeats a value.

**Events** n/a

**Example** `{"code":-32602,"message":"the params are missing or malformed","data":{"code":"friends.bad-request","retryable":false}}`

**Notes** `src/wire.rs` `INVALID_PARAMS`.
