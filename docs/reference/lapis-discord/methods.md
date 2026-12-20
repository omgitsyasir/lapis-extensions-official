# `lapis-discord` methods and notifications

The sidecar `lapis-discord` speaks the `Service` protocol v1: the
[long-lived sidecar][sidecar] rules ("Long-lived sidecars (`Service`)") plus the engine context
of the stamped contract `p8-service-context` as core v0.1.0-beta.11 publishes it ([sidecar]
"Events (engine to Service)" and "Requests (Service to engine)": `event` notifications and the
`getGame` / `getPresenceText` requests). Every Service fixture core publishes (vendored in
`fixtures/core/sidecar/`) is replayed by `tests/core_fixtures_*.rs`. Every contract member
name lives in `src/contract/`. `METHODS` and `NOTIFICATIONS_IN` are in
`src/wire.rs`.

Framing: one JSON object per line on stdin and stdout. Incoming lines over 8 MiB, lines that
are not a JSON-RPC object and messages with neither `method` nor `id` are skipped with one
stderr line and no answer; the process keeps running. Any other request is answered
[`-32601`](errors.md#-32601). Unknown notifications are ignored. Diagnostics go to stderr as
`lapis-discord: <line>` and hold ids, event types, error codes and counts only: never host
params, settings values, titles, rich-presence text or artwork URLs.

### `initialize`

**Since** 0.1.0-beta.1

**Params** `{protocolVersion: 1, kind: "Service", deviceId, engineVersion, hostParams}`. Read
from `hostParams` (missing or not an object: the defaults):

| Member | Type | Meaning |
| :--- | :--- | :--- |
| `applicationId` | string | The host's Discord application (17 to 20 digits); used when the game has no `applicationId` of its own. An invalid id counts as absent and is reported as [`discord.invalid-setting`](errors.md#discordinvalid-setting) in [`status`](#status). |
| `launcherVisible` | boolean | The launcher window is shown (not minimized or hidden to the tray). The "Browsing library" presence needs it `true`, with `browsing` on, no live run and the input-idle check (`idleHideMinutes`) not fired. Absent or anything but `true` is `false`. `launcherIdle` is no longer read. |
| `language` | string | The host's BCP 47 UI language, supplied by the engine; presence text is requested in it. Absent or empty: `en`. |

Other members are ignored. `deviceId` and `engineVersion` are not used.

**Result** `{"protocolVersion": 1}`: the version this sidecar speaks, whatever the host sent
(the engine refuses a mismatch itself; the spec says any other version fails the start for
good).

**Errors** none.

**Events** Starts the service: from now on [`event`](#event) notifications are handled and
[`statusChanged`](#statuschanged) is sent on every status change.

**Example** `{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":1,"kind":"Service","deviceId":"9e2a0000-0000-4000-8000-000000000001","engineVersion":"0.1.0-beta.11","hostParams":{"applicationId":"123456789012345678","launcherVisible":true,"language":"de"}}}`
answers `{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}`.

**Notes** A second `initialize` only applies its `hostParams` again. Events and
`hostParamsChanged` sent before the first `initialize` are ignored. Host params are never
logged.

### `status`

**Since** 0.1.0-beta.1

**Params** none (any params are ignored).

**Result** `{discord, detected, showing, problem?}`:

| Member | Type | Meaning |
| :--- | :--- | :--- |
| `discord` | `"connected"` \| `"disconnected"` | The Discord IPC link. With nothing to show the service does not connect, so `disconnected` is normal then. |
| `detected` | boolean | Whether a local Discord IPC endpoint is present (or `discord` is `"connected"`). Allows detecting an idle Discord client without connecting or handshaking. |
| `showing` | boolean | An activity is currently set in Discord: something is wanted (a game's presence or the browsing presence), the link is connected, and no connection or activity `problem` is reported. Never `null`. |
| `problem` | `{code, message}` | Absent when there is none; at most one, see [Problem codes](#problem-codes). |

**Errors** none.

**Events** n/a

**Example** `{"jsonrpc":"2.0","id":2,"method":"status","params":{}}` answers
`{"jsonrpc":"2.0","id":2,"result":{"discord":"connected","detected":true,"showing":true}}`.

**Notes** Before `initialize` it answers `{"discord":"disconnected","detected":<bool>,"showing":false}`.
`showing` does not tell a game from browsing. Since 0.1.0-beta.6 a rejected activity
(`discord.rejected`) or a failed connection/handshake while Discord is present is reported in
`problem` and clears `showing` until Discord accepts an activity; a stopped or absent Discord
stays the plain `disconnected` state without a problem.

Fixtures: [`status-connected-showing.json`](../../../fixtures/discord/status-connected-showing.json),
[`status-disconnected-application-id-missing.json`](../../../fixtures/discord/status-disconnected-application-id-missing.json)
and [`status-disconnected-library-missing.json`](../../../fixtures/discord/status-disconnected-library-missing.json)
predate `detected`; `tests/status_fixtures.rs` checks `detected` separately and compares the remaining fields against each.

#### Problem codes

Every code `problem` can carry, in order of precedence (the first that applies is reported):

| `problem.code` | Meaning | Fix the launcher should offer |
| :--- | :--- | :--- |
| [`discord.library-missing`](errors.md#discordlibrary-missing) | The engine answered `getGame` with `-32601`: the extension lacks the `library` permission, or the engine is older than v0.1.0-beta.10. Not retried; no game presence is shown; browsing can still show, but only while no run is live. Cleared only by a successful `getGame`, with a `statusChanged`. A `-32601` from `getPresenceText` alone never sets it (presence text is just off, see [Requests to the engine](#requests-to-the-engine)). | "Grant permission": open Extensions → lapis-discord permissions. If the permission is already granted, the engine is too old; show "Update Lapis". |
| [`discord.invalid-setting`](errors.md#discordinvalid-setting) | The host param `applicationId` is not 17 to 20 digits. It is treated as absent. Reported whether or not anything would show. | No user fix: the launcher build's `LAPIS_DISCORD_APP_ID` is malformed. Show the message and do not offer an action. |
| [`discord.application-id-missing`](errors.md#discordapplication-id-missing) | A run is selected and its privacy is not off, but there is no application id: no per-game `applicationId` and no host param. | Open the game's settings → Discord → application id. Or, if the build has no host id, explain that this build ships without one. |
| [`discord.handshake`](errors.md#discordhandshake), [`discord.closed`](errors.md#discordclosed), [`discord.io`](errors.md#discordio) | Since 0.1.0-beta.6, a connection or handshake failure while a local Discord IPC endpoint is detected: Discord closed the connection (for example `4000 Invalid Client ID`), the handshake timed out, or the stream failed. The supervisor keeps retrying with backoff; `discord` is `"disconnected"`. | For a handshake timeout on a valid id, enable Discord Social SDK for the application in the Discord Developer Portal (Discord Social SDK > Getting Started > Submit); an invalid id should be corrected. |
| [`discord.rejected`](errors.md#discordrejected) | Since 0.1.0-beta.6, Discord answered `SET_ACTIVITY` with an `ERROR` event (after the standard-RPC fallback also failed). The link stays `"connected"` while `showing` is false and `problem.message` carries Discord's reason. | Show Discord's message; the next changed activity is sent normally and clears the problem when accepted. |

Codes not in the table, such as [`discord.not-running`](errors.md#discordnot-running), are
transient while Discord is absent: they never appear in `status.problem`;
`discord: "disconnected"` with `detected: false` reflects them instead. Permissions come from
the manifest at install, so gaining `library` normally means a reinstall or update, which
restarts the sidecar anyway; clearing `discord.library-missing` without a restart covers the
rest.

### `hostParamsChanged`

**Since** 0.1.0-beta.1

**Params** `{hostParams}`: the whole new object, read as in [`initialize`](#initialize).

**Result** n/a (notification).

**Errors** n/a

**Events** The presence is rendered again: a new `applicationId` reconnects Discord with it, a
`launcherVisible` change shows or clears the browsing presence. A changed `language` requests
`getPresenceText` again for every live game. May change [`statusChanged`](#statuschanged).

**Example** `{"jsonrpc":"2.0","method":"hostParamsChanged","params":{"hostParams":{"applicationId":"223456789012345678","language":"en"}}}`

**Notes** Never restarts the process. Never logged.

### `event`

**Since** 0.1.0-beta.1

**Params** `{type, ...}`, one run event of this device (contract `p8-service-context`):

| `type` | Members read | Effect |
| :--- | :--- | :--- |
| `type` | Required | Optional | Effect |
| :--- | :--- | :--- | :--- |
| `runStarted` | `gameId`, `runId`, `pids`, `startedAtMs` | `attributes` (absent: empty) | A live run; `getGame` for its game unless known. |
| `runPidsChanged` | `gameId`, `runId`, `pids` | | Replaces the run's process set (focus). |
| `runEnded` | `gameId`, `runId` | `endedAtMs`, `sessionSeconds` (read, not used) | Removes the run; the next live run shows, or nothing / browsing. |
| `runAttributesChanged` | `gameId`, `runId`, `attributes` | | Replaces the attributes; `private` exactly `"true"` turns the presence off. |
| `richPresence` | `gameId`, `runId` | `platform`, `status`, `fields` (absent: empty) | Replaces the rich-presence map (empty clears); `status` is added as the `status` key when `fields` has none. |
| `achievementUnlocked` | `gameId`, `apiName`, `unlockedAtMs` | `displayName`, `source` | With `displayName`, the live runs of the game flash `Achievement unlocked: <displayName>` for `achievementFlashSeconds`; without it, nothing. |
| `gameChanged` | `gameId` | | `getGame` again for a live game, then `getPresenceText` again (the old table stays in use until the new answer). |
| `gameExtensionSettingsChanged` | `gameId` | | `getGame` again (its `settings` are the game's settings); the presence text is not asked again. |
| `eventsDropped` | `count` | | Every live run's pids count as stale (focus unknown until its next `runPidsChanged`), rich presence is kept until the next `richPresence`, and `getGame` and then `getPresenceText` run again for every live game (a dropped `gameChanged` may hide behind it). Logged once with the count. Core sends it unasked. |

Only the members the service uses are required, so an end or a rich-presence update is never
lost to a member it does not need. `statsUpdated` and unknown types are ignored silently. A
known type with a missing or mistyped required member is ignored with one stderr line naming
only the type; a mistyped optional member counts as absent, except a `fields` or `attributes`
that is present but not an object, which drops the event; non-string values in `fields` and
`attributes` are skipped; `pids` must all be `u32`. Events naming a run that is not live are
ignored.

**Result** n/a (notification).

**Errors** n/a

**Events** May change the presence and [`statusChanged`](#statuschanged); sends the
[engine requests](#requests-to-the-engine).

**Example** `{"jsonrpc":"2.0","method":"event","params":{"type":"runStarted","gameId":"g-hk","runId":"r1","pids":[4120],"startedAtMs":1700000000000,"attributes":{}}}`

**Notes** Only this device's runs reach the service, so only the device actually playing
posts. `runAttributesChanged` may be lost past the engine's 1,024-event cap and `getGame` does
not return attributes, so after `eventsDropped` the last known attributes stay (Q4).

### `shutdown`

**Since** 0.1.0-beta.1

**Params** none.

**Result** n/a (notification).

**Errors** n/a

**Events** n/a

**Example** `{"jsonrpc":"2.0","method":"shutdown","params":{}}`

**Notes** Stops the service: the Discord activity is cleared (at most 5 s, within core's 10 s
grace), stdout is flushed and the process exits 0. The end of stdin does the same.

### `$/cancel`

**Since** 0.1.0-beta.1

**Params** `{id}`.

**Result** n/a (notification).

**Errors** n/a

**Events** n/a

**Example** `{"jsonrpc":"2.0","method":"$/cancel","params":{"id":2}}`

**Notes** Ignored: `initialize` and `status` answer at once, there is nothing to cancel.

### `statusChanged`

**Since** 0.1.0-beta.1

**Params** The [`status`](#status) result object, `{discord, detected, showing, problem?}`, sent
whenever it changes (bursts are coalesced; the engine forwards it to the application as
`extensionNotification`).

**Result** n/a (notification, sidecar to engine).

**Errors** n/a

**Events** n/a

**Example** `{"jsonrpc":"2.0","method":"statusChanged","params":{"discord":"disconnected","detected":false,"showing":false,"problem":{"code":"discord.application-id-missing","message":"no Discord application id: set one for the game or let the host provide one"}}}`

**Notes** Not sent before `initialize` and not for an unchanged status.

## Requests to the engine

The service sends two requests of the contract (not surfaces of this extension: they are
core's methods). They need the manifest permission `library`, which both
[manifests](manifest.md) list.

- `getGame {gameId}`: the game record (title, tags, collections, links, provider ids, artwork,
  platform, playtime, achievements, device, and this extension's effective `settings` for the
  game).
- `getPresenceText {gameId, language}`: the rich-presence localization table in `language`
  (the host's, else `en`), or `null`.

Rules:

- Ids are strings `d1`, `d2`, ... (never colliding with the engine's integer ids); a response
  to an unknown id is ignored with one stderr line.
- At most 20 requests in any rolling second across both methods; a request waits for its slot,
  it is never dropped.
- Each request is given up after 15 s. `extension.rateLimited` is retried after 1 s, at most 3
  times.
- At most one `getGame` in flight per game; a trigger meanwhile (`gameChanged`, settings
  changed, `eventsDropped`) runs it once more after it returns. The game is shown as soon as
  `getGame` answers; `getPresenceText` follows and the presence is rendered again with it.
- `getGame` failing (timeout, error) for a game without facts yet is retried after 15 s, 60 s
  and 300 s; a game with facts keeps them. `game.notFound` drops the game from the selection
  (no retry).
- `getPresenceText` answering `null`, an error or nothing within 15 s is retried after 15 s,
  60 s and 300 s (at most 3 per game and language); meanwhile `steam_display` tokens are
  unresolved (the `unresolved` setting decides what shows). Only the format
  `steam-rich-presence` is used (`tokens` in the language, `fallback.tokens` as English);
  another format is ignored and not asked again until the next `gameChanged`. After
  `gameChanged` (or `eventsDropped`) the text is asked again; the old table stays in use until
  a new table arrives, and a failed refetch keeps it (retried as above).
- `engine.invalidLanguageTag` from `getPresenceText` is not retried until the host language
  changes (one stderr line naming `getPresenceText` and the code). Any other error, `-32602`
  included, is retried as above.
- `-32601` is tracked per call (a core without these calls, or no `library` permission), and
  neither call is retried. From `getGame` it sets the problem
  [`discord.library-missing`](errors.md#discordlibrary-missing) and nothing is shown for runs
  (browsing still can while no run is live); later triggers (`runStarted`, `gameChanged`,
  `eventsDropped`) still ask, and only a successful `getGame` clears it. From
  `getPresenceText` it only turns presence text off: no problem, the run stays shown and
  unresolved tokens follow the `unresolved` setting. The next successful `getPresenceText`
  (`null` included) turns it on again, and so does a successful `getGame`, after which the text
  is asked once more. One stderr line per change, without values.

## Which run is shown

The live run with the greatest `startedAtMs` (ties: the later `runStarted`), among runs whose
game has been read and was found. While a newer run's game is still being read, the previous
run stays shown; when the shown run ends, the next one is chosen. With no live run at all,
browsing shows when the config's `browsing` is on, `launcherVisible` is true, the host's
`applicationId` is valid and the input-idle check has not fired (config `idleHideMinutes`; the
idle probe is polled every 2 s while browsing could show and the setting is set; unknown idle
never hides); otherwise nothing.

A presence that reads focus or idle time (`hideUnfocused`, `idleHideMinutes`) waits for the
first probe reading before Discord is updated, at most 1 s (a slower reading counts as unknown,
which never hides), so a presence that should be hidden is never shown first. `status.showing`
follows what was actually sent.

[sidecar]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.11/protocol/v1/lapis-extension-sidecar.md
