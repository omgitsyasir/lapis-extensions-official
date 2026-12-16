# `lapis-meta-steam` methods

The methods in `METHODS` (`src/wire.rs`) and the one notification the host sends. Requests are
JSON-RPC 2.0 with `"id": 1` on one line; see the [sidecar protocol][sidecar].

Every method takes these common `params` (other members are ignored):

| Param | Type | Rule (`src/wire.rs`) |
| :--- | :--- | :--- |
| `protocolVersion` | integer | must be `1`, else `-32602` `steam.bad-request` |
| `capability` | string | must be `metadata:steam`, else `-32602` `steam.bad-request` |
| `language` | string | BCP 47, e.g. `en`; mapped to a Steam language (`src/language.rs`) |
| `dataDir` | string | the data folder (see [Data folders](README.md#data-folders)) |

A missing common param or one of the wrong type is `-32602` `steam.bad-request`. A method not in
`METHODS` gets a plain [`-32601`](errors.md#-32601). The protocol's `version` method is not
implemented, so it is answered with that plain `-32601` too (the host reports
`version.unsupported`).

### `describe`

**Since** 0.1.0 (`logo`, `screenshots` and `trailers` since 0.3.0, `savePaths` since 0.4.0, `configPathHints` since 0.6.0-beta.1)

**Params** The common params, plus `canonicalId` (string, `steam:<digits>` that fit a `u32`) and
`stagingDir` (string, optional; images are downloaded only when it is an absolute path to an
existing folder). Other protocol params such as `title` are ignored.

**Result** One description object per [lapis-describe.schema.json][describe-schema], with the
members `metadata`, `artwork`, `logo`, `screenshots`, `trailers`, `dlc`, `achievements`,
`savePaths` and `configPathHints`; a member Steam has nothing for is left out. `savePaths` holds save path rules as
the [sidecar protocol][sidecar]'s `savePaths` (`lapis_domain::SavePathRule`), at most 256,
already filtered by the host's Rules (crate README,
[Save path hints](../../../extensions/lapis-meta-steam/README.md#save-path-hints)). Contents per
member: crate README,
[What it returns](../../../extensions/lapis-meta-steam/README.md#what-it-returns).
`configPathHints` is the [sidecar protocol][sidecar]'s member since lapis-core v0.1.0-beta.8:
`[{"rule": {"path", "snapshot"}, "reason"}]` (the rule as `set_config_paths` takes it,
`reason` at most 256 bytes), at most 32, only for the OS the program runs on, always
`snapshot: false`; older hosts ignore it (crate README,
[Config path hints](../../../extensions/lapis-meta-steam/README.md#config-path-hints)).

**Errors** [`-32700`](errors.md#-32700); [`-32602`](errors.md#-32602) with
[`steam.bad-request`](errors.md#steambad-request) or
[`steam.unsupported-game`](errors.md#steamunsupported-game) (a `canonicalId` that is not
`steam:<digits>`); [`-32000`](errors.md#-32000) with
[`steam.not-found`](errors.md#steamnot-found),
[`steam.rate-limited`](errors.md#steamrate-limited),
[`steam.unavailable`](errors.md#steamunavailable),
[`steam.bad-response`](errors.md#steambad-response) or
[`steam.achievements-unavailable`](errors.md#steamachievements-unavailable).

**Events** n/a (no notifications are sent).

**Example**

```text
> {"jsonrpc":"2.0","id":1,"method":"describe","params":{"protocolVersion":1,"capability":"metadata:steam","canonicalId":"steam:105600","title":"Terraria","language":"en","stagingDir":"C:/steam-staging","dataDir":"."}}
< {"jsonrpc":"2.0","id":1,"result":{"metadata":{"developers":["Re-Logic"],...},"artwork":[...],"logo":{...},"screenshots":[...],"trailers":[...],"dlc":[...],"achievements":[...]}}
```

The full expected description for this game is in
[fixtures/steam/105600/expected_description.json](../../../fixtures/steam/105600/expected_description.json).

**Notes** Reads the optional [`webApiKey`](manifest.md#webapikey) (from
[`LAPIS_EXTENSION_SECRETS`](README.md#lapis_extension_secrets), else the legacy
`<dataDir>/config.json`) for the keyed achievements schema; without it, or when Steam refuses
it, the keyless endpoints are used. Reads [`saveHints`](manifest.md#savehints) from the engine's
file named by [`LAPIS_EXTENSION_CONFIG`](README.md#lapis_extension_config), else the legacy
`config.json`, else `true`; see [Config](README.md#config). Uses `<dataDir>/cache/`
only for the api.steamcmd.net app info behind `savePaths` and `configPathHints`; a failure of
that source only leaves `savePaths` and `configPathHints` out. Image files go to `<stagingDir>/img/`; a failed image never
fails the request. If the store page or the achievements cannot be fetched for a passing reason
the whole request fails rather than answer partially.

### `search`

**Since** 0.2.0

**Params** The common params, plus `query` (string; trimmed, then 1 to 200 characters) and
`limit` (integer, 1 to 50).

**Result** `{"candidates": [...]}`, at most `limit` games whose names match, each with
`canonicalId`, `title` and, when known, `releaseYear`, `tags`, `artwork` (`capsuleUrl`,
`coverUrl`, `headerUrl`, `heroUrl`; addresses only) and `shortDescription`. Shape: the
[`search` section][search] of the sidecar protocol.

**Errors** [`-32700`](errors.md#-32700); [`-32602`](errors.md#-32602) with
[`steam.bad-request`](errors.md#steambad-request) (empty or too long `query`, `limit` outside
1 to 50, a missing param); [`-32000`](errors.md#-32000) with
[`steam.rate-limited`](errors.md#steamrate-limited),
[`steam.unavailable`](errors.md#steamunavailable) or
[`steam.bad-response`](errors.md#steambad-response).

**Events** n/a (no notifications are sent).

**Example**

```text
> {"jsonrpc":"2.0","id":1,"method":"search","params":{"protocolVersion":1,"capability":"metadata:steam","query":"celeste","limit":10,"language":"en","dataDir":"."}}
< {"jsonrpc":"2.0","id":1,"result":{"candidates":[{"canonicalId":"steam:504230","title":"Celeste","releaseYear":2018,"artwork":{"capsuleUrl":"https://shared.akamai.steamstatic.com/..."},"shortDescription":"Help Madeline survive her inner demons...","tags":["Pixel Graphics","Indie",...]},...]}}
```

Full expected answer:
[fixtures/steam/search/expected_search_celeste.json](../../../fixtures/steam/search/expected_search_celeste.json).

**Notes** No key is needed. Steam's answers are kept in `<dataDir>/cache/` (30 minutes for the
search and its enrichment, 24 hours for tag names). Nothing found is an empty `candidates`
list, not an error. If the tag names or the `GetItems` enrichment fail, candidates are still
sent without what those would have added.

### `discover`

**Since** 0.2.0

**Params** The common params, plus `mode` (string, `tags` or `byTag`). For `byTag` also `tagId`
(string of 1 to 10 digits that fits a `u32`, as in a `tags` result) and `limit` (integer, 1 to
50). `tagId` and `limit` are ignored for `tags`.

**Result** For `tags`: `{"groups": [...]}` with two groups, Themes & Moods (`kind` `mood`) and
Genres (`kind` `genre`); each tag has `id`, `name` and, when known, `gameCount` and up to four
`artUrls`. For `byTag`: `{"candidates": [...]}` as for [`search`](#search). Shape: the
[`discover` section][discover] of the sidecar protocol.

**Errors** [`-32700`](errors.md#-32700); [`-32602`](errors.md#-32602) with
[`steam.bad-request`](errors.md#steambad-request) (an unknown `mode`, `byTag` without `tagId` or
`limit`, a bad `tagId` or `limit`); [`-32000`](errors.md#-32000) with
[`steam.rate-limited`](errors.md#steamrate-limited),
[`steam.unavailable`](errors.md#steamunavailable) or
[`steam.bad-response`](errors.md#steambad-response).

**Events** n/a (no notifications are sent).

**Example**

```text
> {"jsonrpc":"2.0","id":1,"method":"discover","params":{"protocolVersion":1,"capability":"metadata:steam","mode":"tags","language":"en","dataDir":"."}}
< {"jsonrpc":"2.0","id":1,"result":{"groups":[{"id":"themes-moods","kind":"mood","title":"Themes & Moods","tags":[{"id":"4166","name":"Atmospheric","artUrls":["https://..."]},...]},{"id":"genres","kind":"genre","title":"Genres","tags":[{"id":"19","name":"Action",...},...]}]}}
> {"jsonrpc":"2.0","id":1,"method":"discover","params":{"protocolVersion":1,"capability":"metadata:steam","mode":"byTag","tagId":"1625","limit":10,"language":"en","dataDir":"."}}
< {"jsonrpc":"2.0","id":1,"result":{"candidates":[...]}}
```

Full expected answers: [fixtures/steam/search/expected_discover_tags.json](../../../fixtures/steam/search/expected_discover_tags.json)
and [expected_discover_bytag_1625.json](../../../fixtures/steam/search/expected_discover_bytag_1625.json).

**Notes** No key is needed. Uses the cache (6 hours for tag lists and the games of a tag,
24 hours for tag names). A cold `tags` makes at most 15 Steam requests; a warm one makes none.
`byTag` lists games in Steam's popularity order.

### `cancel`

**Since** 0.1.0

**Params** None: `{"jsonrpc":"2.0","method":"cancel"}`, a notification from the host on stdin
after the request.

**Result** n/a (a notification has no response). The process exits at once with status 0 and
sends no response line.

**Errors** n/a. Other lines on stdin, unreadable lines and the end of stdin are ignored.

**Events** n/a

**Example**

```text
> {"jsonrpc":"2.0","method":"cancel"}
```

**Notes** Matches any JSON line whose `method` is `cancel` (`src/main.rs`, `cancelled`); lines
are read up to 1 MiB each. Per the [`cancel` section][cancel] of the protocol, whatever a
metadata provider answers after `cancel` is not used, so exiting without a response is allowed.

[sidecar]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.8/protocol/v1/lapis-extension-sidecar.md
[describe-schema]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.8/protocol/v1/lapis-describe.schema.json
[search]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.8/protocol/v1/lapis-extension-sidecar.md#search-host-to-sidecar
[discover]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.8/protocol/v1/lapis-extension-sidecar.md#discover-host-to-sidecar
[cancel]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.8/protocol/v1/lapis-extension-sidecar.md#cancel-host-to-sidecar
