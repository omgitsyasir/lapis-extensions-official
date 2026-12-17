# `lapis-p2p-friends` errors

Every failure inside the sidecar is a `FriendsError { code, message }` (`src/error.rs`). Codes
are kebab-case because the sidecar protocol requires `data.code` to match
`^[a-z0-9][a-z0-9._-]{0,63}$`. Messages never contain message bytes or peer names and are cut to
2 KiB. The `friends.*` codes are provisional: the agreed contract names none for the `friend.*`
requests, and core was asked to name them. The `p2p.*` codes are the `problem` codes of the
status object; they are never sent as request errors.

`ErrorCode::retryable` is true for `friends.unavailable`, `p2p.daemon-unavailable` and
`p2p.topics-failed` (daemon trouble only).

## Codes

### `friends.bad-request`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** Params the host sent are malformed: a bad `ttlSeconds` (0 or over 604800), invalid base64, more than 32 transports, a transport with a malformed kind or an id over 128 bytes. Retryable: no.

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

**Errors** The daemon cannot be reached while pairing, or does not offer pairing. Retryable: yes.

**Events** n/a

**Example** `{"code":"friends.unavailable","retryable":true}`

**Notes** `ErrorCode::Unavailable`. A send never uses it: a send that cannot reach the daemon is `unreachable` in the result.

### `p2p.app-messages-missing`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** Status problem: the daemon predates app messages (`app.messages` is not among its capabilities). The sidecar registers no topic and every send is `unreachable`. Retryable: no.

**Events** n/a

**Example** `{"code":"p2p.app-messages-missing","message":"..."}` as the `problem` of `status`

**Notes** `ErrorCode::AppMessagesMissing`. Interim state until lapis-p2p ships app messages; the user has to update the p2p extension.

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
