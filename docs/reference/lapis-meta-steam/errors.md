# `lapis-meta-steam` errors

An error response is one line (`src/wire.rs`, `error_line`):

```json
{"jsonrpc":"2.0","id":1,"error":{"code":-32000,"message":"Steam could not be reached","data":{"code":"steam.unavailable","retryable":true}}}
```

- `code`: one of the four JSON-RPC codes below.
- `message`: shown to the player. It never holds a URL, a key or file contents.
- `data`: `{code, retryable, action?}`, present on every error except the plain `-32601`.
  `retryable` is `true` only for `steam.rate-limited` and `steam.unavailable`; `action` is set
  only for `steam.achievements-unavailable` (`src/error.rs`).

Codes the host itself produces (`sidecar.timeout`, `sidecar.protocol`, ...) are listed in the
protocol's [Codes the host produces][host-codes] and are not repeated here.

## JSON-RPC codes

### `-32700`

**Since** 0.1.0

**Params** n/a

**Result** n/a

**Errors** Carries `data.code` [`steam.bad-request`](#steambad-request), message "the request is
not a JSON-RPC 2.0 message with id 1".

**Events** n/a

**Example** `{"jsonrpc":"2.0","id":1,"error":{"code":-32700,"message":"the request is not a JSON-RPC 2.0 message with id 1","data":{"code":"steam.bad-request","retryable":false}}}`

**Notes** Used when the line is not JSON, `jsonrpc` is not `"2.0"`, or `id` is not `1`
(including a request line longer than 1 MiB, which is cut and then fails to parse). The response
still has `id` 1.

### `-32601`

**Since** 0.1.0; plain, without `data`, since 0.3.0 (commit `6c8efec`; earlier it carried
`steam.bad-request`).

**Params** n/a

**Result** n/a

**Errors** No `data` object: `{"code":-32601,"message":"method not found"}`.

**Events** n/a

**Example** `{"jsonrpc":"2.0","id":1,"error":{"code":-32601,"message":"method not found"}}`

**Notes** Answers any method not in `METHODS` (`describe`, `search`, `discover`,
`presenceText`), including the
protocol's `version`. Without a `data.code` the host maps it to its own unsupported error
(`metadata.unsupported`, or `version.unsupported` for `version`), see
[Codes the host produces][host-codes].

### `-32602`

**Since** 0.1.0

**Params** n/a

**Result** n/a

**Errors** Carries [`steam.bad-request`](#steambad-request) or
[`steam.unsupported-game`](#steamunsupported-game).

**Events** n/a

**Example** `{"jsonrpc":"2.0","id":1,"error":{"code":-32602,"message":"the limit is from 1 to 50","data":{"code":"steam.bad-request","retryable":false}}}`

**Notes** Bad `params`: a missing or mistyped param, `protocolVersion` not 1, `capability` not
`metadata:steam`, a `canonicalId` that is not `steam:<digits>` or a `presenceText` `externalId`
that is not `<digits>` or `steam:<digits>` (`steam.unsupported-game`), an
empty or longer than 200 characters `query`, a `limit` outside 1 to 50, an unknown `mode`,
`byTag` without `tagId` and `limit`, or a `tagId` that is not a Steam tag id.

### `-32000`

**Since** 0.1.0

**Params** n/a

**Result** n/a

**Errors** Carries any of [`steam.not-found`](#steamnot-found),
[`steam.rate-limited`](#steamrate-limited), [`steam.unavailable`](#steamunavailable),
[`steam.bad-response`](#steambad-response) or
[`steam.achievements-unavailable`](#steamachievements-unavailable).

**Events** n/a

**Example** See the top of this page.

**Notes** Every failure after the request was accepted (`From<Error> for Failure`), including an
answer that could not be written or is larger than 8 MiB, or 1 MiB for `presenceText`
(`steam.bad-response`).

## `data.code` values

### `steam.bad-request`

**Since** 0.1.0

**Params** n/a

**Result** n/a

**Errors** Retryable: no. No `action`. Sent with [`-32700`](#-32700) or [`-32602`](#-32602).

**Events** n/a

**Example** `"data":{"code":"steam.bad-request","retryable":false}`

**Notes** The request is not a `describe`, `search`, `discover` or `presenceText` that can be
served; the
message names the reason (e.g. "only protocol version 1 is spoken", "byTag needs a tagId and a
limit"). All methods.

### `steam.unsupported-game`

**Since** 0.1.0

**Params** n/a

**Result** n/a

**Errors** Retryable: no. No `action`. Sent with [`-32602`](#-32602).

**Events** n/a

**Example** `"error":{"code":-32602,"message":"only Steam games with a numeric app id can be described","data":{"code":"steam.unsupported-game","retryable":false}}`

**Notes** `describe`: `canonicalId` is not `steam:` followed by digits that fit a `u32`.
`presenceText` (since 0.7.0-beta.1): `externalId` is not such digits, with or without the
`steam:` prefix.

### `steam.not-found`

**Since** 0.1.0

**Params** n/a

**Result** n/a

**Errors** Retryable: no. No `action`. Sent with [`-32000`](#-32000).

**Events** n/a

**Example** `"error":{"code":-32000,"message":"Steam has nothing on this game","data":{"code":"steam.not-found","retryable":false}}`

**Notes** `describe` only: neither the store page, nor `GetItems`, nor the achievements know the
app (`src/resolve.rs`). `search` and `discover` answer an empty list instead, and
`presenceText` an empty `tokens` table.

### `steam.rate-limited`

**Since** 0.1.0

**Params** n/a

**Result** n/a

**Errors** Retryable: yes. No `action`. Sent with [`-32000`](#-32000).

**Events** n/a

**Example** `"data":{"code":"steam.rate-limited","retryable":true}`, message "Steam is limiting
requests; try again later".

**Notes** Steam answered HTTP 429 to a request the result depends on, after the client's own
retries, or asked to wait longer than the client will (`src/http.rs`). All methods.

### `steam.unavailable`

**Since** 0.1.0

**Params** n/a

**Result** n/a

**Errors** Retryable: yes. No `action`. Sent with [`-32000`](#-32000).

**Events** n/a

**Example** `"data":{"code":"steam.unavailable","retryable":true}`, message "Steam could not be
reached".

**Notes** A network failure, a timeout or an HTTP 5xx on a request the result depends on, after
the client's own retries (`src/http.rs`). All methods.

### `steam.bad-response`

**Since** 0.1.0

**Params** n/a

**Result** n/a

**Errors** Retryable: no. No `action`. Sent with [`-32000`](#-32000).

**Events** n/a

**Example** `"data":{"code":"steam.bad-response","retryable":false}`, message "Steam's answer was
not understood".

**Notes** Steam's answer could not be read or understood, Steam refused a request, or the
sidecar's own answer could not be written or is over 8 MiB (or over 1 MiB for `presenceText`).
All methods.

### `steam.achievements-unavailable`

**Since** 0.1.0

**Params** n/a

**Result** n/a

**Errors** Retryable: no. Sent with [`-32000`](#-32000). `action` depends on the key:
no key configured: "Add a Steam Web API key (webApiKey) in this extension's settings."; key
refused by Steam: "Check the Steam Web API key (webApiKey) in this extension's settings."; a key
Steam did not refuse: no `action`. (Before 0.5.0-beta.2 both texts pointed at `config.json` in
the data folder.)

**Events** n/a

**Example** `"error":{"code":-32000,"message":"Steam's achievements for this game could not be read","data":{"code":"steam.achievements-unavailable","retryable":false,"action":"Add a Steam Web API key (webApiKey) in this extension's settings."}}`

**Notes** `describe` only: the store page says the game has achievements, and neither the keyed
nor the keyless endpoint gave them (`src/achievement_source.rs`). A passing failure of either
endpoint is reported as `steam.rate-limited` or `steam.unavailable` instead.

[host-codes]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.10/protocol/v1/lapis-extension-sidecar.md#codes-the-host-produces
