# `lapis-discord` errors

Every failure inside the service is a `DiscordError { code, message }` (`src/error.rs`). Codes
are kebab-case because the sidecar protocol requires `data.code` to match
`^[a-z0-9][a-z0-9._-]{0,63}$`. Messages never contain secrets and are cut to 2 KiB.
`ErrorCode::retryable` is true for `discord.not-running`, `discord.closed` and `discord.io`.

On the wire neither method fails: `initialize` and `status` always answer, and an
unknown method is [`-32601`](#-32601). The codes reach the host as the `problem` of
[`status`](methods.md#status) and [`statusChanged`](methods.md#statuschanged)
(`discord.library-missing`, `discord.invalid-setting`, `discord.application-id-missing`); the
link errors (`discord.not-running`, `discord.closed`, ...) are retried by the supervisor and
show as `discord: "disconnected"`. The envelope for a failing method would be
[`-32000`](#-32000) with `data.code` and `data.retryable`, as in the other extensions.

## Wire codes

### `-32000`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** The JSON-RPC server error with `data: {code, retryable}`. This service sends none
today. It reads it in the engine's answers to its own requests: `data.code` `game.notFound`
drops the game, `extension.rateLimited` is retried after 1 s (at most 3 times),
`engine.invalidLanguageTag` stops `getPresenceText` until the host language changes, any other
code counts as a failed request (retried per the schedule in [methods.md](methods.md#requests-to-the-engine)).

**Events** n/a

**Example** `{"code":-32000,"message":"game not found","data":{"code":"game.notFound","retryable":false}}`

**Notes** `src/wire.rs` `SERVER_ERROR`; the engine's codes are in `src/contract/requests.rs`.

### `-32601`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** Sent for any request other than `initialize` and `status` (no `data`). Received in
an answer to `getGame` or `getPresenceText`, it means the engine does not offer that call (no
`library` permission, or a core before v0.1.0-beta.10). Tracked per call and never retried:
from `getGame` it is [`discord.library-missing`](#discordlibrary-missing); from
`getPresenceText` it only turns presence text off (no problem, the run stays shown).

**Events** n/a

**Example** `{"code":-32601,"message":"method not found"}`

**Notes** `src/wire.rs` `METHOD_NOT_FOUND`.

## Error codes

### `discord.not-running`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** Retryable: Yes. No IPC endpoint answered: no `\\?\pipe\discord-ipc-0..9` pipe on Windows, no `discord-ipc-0..9` socket under the runtime, temp, Snap or Flatpak folders elsewhere.

**Events** n/a

**Example** `discord.not-running: no Discord IPC endpoint answered; is Discord running?`

**Notes** Not shown to the user while the supervisor retries (1, 2, 4, 8, 16, then every 30 s); [`status`](methods.md#status) reports `discord: "disconnected"`.

### `discord.handshake`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** Retryable: No. The application id is not 17 to 20 digits (checked before anything is sent), Discord answered the handshake with an `ERROR` event, or Discord did not answer the handshake within 10 s.

**Events** n/a

**Example** `discord.handshake: the Discord application id must be 17 to 20 digits`

**Notes** Discord usually rejects an unknown application id by closing the connection instead (`discord.closed` with code 4000). Since 0.1.0-beta.6 the supervisor reports a handshake failure while a local Discord endpoint is detected as the `problem` of [`status`](methods.md#status); a silent timeout on a valid id usually means the application does not have the Discord Social SDK enabled in the Discord Developer Portal.

### `discord.protocol`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** Retryable: No. A frame with an unknown opcode, a length over 64 KiB (rejected before reading the body), or a body that is not JSON; also a frame of ours that would be over 64 KiB.

**Events** n/a

**Example** `discord.protocol: unknown opcode 9`

**Notes** The supervisor drops the session and reconnects. Since 0.1.0-beta.6 a failure while a local Discord endpoint is detected is reported as the `problem` of [`status`](methods.md#status).

### `discord.closed`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** Retryable: Yes. Discord sent a `CLOSE` frame or the stream ended. The message carries Discord's close code and message when given.

**Events** n/a

**Example** `discord.closed: Discord closed the connection (4000): Invalid Client ID`

**Notes** Discord quitting or restarting gives this; the supervisor reconnects with backoff and re-sends the current activity.

### `discord.rejected`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** Retryable: No. Discord answered `SET_ACTIVITY` with an `ERROR` event; the message is Discord's.

**Events** n/a

**Example** `discord.rejected: Discord error 4000: child "activity" fails because ...`

**Notes** The supervisor keeps the session and does not retry the same activity; the next update is sent normally. Since 0.1.0-beta.6 the refusal is reported as the `problem` of [`status`](methods.md#status) (with `showing: false`) until an activity is accepted or the presence is turned off.

### `discord.invalid-setting`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** Retryable: No. `Settings::validate` / `GameOverrides::validate`: a template over 512 characters, more than 2 buttons, a custom button label outside 1 to 32 characters or a URL that is not https or over 512 bytes, more than 64 rules, idle minutes of 0 (internal model; the stored-format parser treats it as unset), or a per-game `applicationId` that is not 17 to 20 digits. `HostParams::check` reports an invalid host `applicationId` the same way (the id then counts as absent).

**Events** n/a

**Example** `discord.invalid-setting: at most 2 buttons`

**Notes** The future settings UI (P8-launcher-01) shows it next to the field. An invalid host `applicationId` is reported as the `problem` of [`status`](methods.md#status).

### `discord.application-id-missing`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** Retryable: No. `build` / `build_effective` found neither a per-game `applicationId` (not used at privacy `generic`) nor a valid host `applicationId` (`NoPlan::ApplicationIdMissing`; `NoPlan::error` gives this code). No application id is compiled in.

**Events** n/a

**Example** `discord.application-id-missing: no Discord application id: set one for the game or let the host provide one`

**Notes** Set a per-game id, or have the host pass `applicationId` in its host params. Reported as the `problem` of [`status`](methods.md#status) while the shown run has no id.

### `discord.io`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** Retryable: Yes. An I/O error on the pipe or socket, or Discord did not answer a command within 10 s (a handshake timeout is `discord.handshake`).

**Events** n/a

**Example** `discord.io: Discord did not answer SET_ACTIVITY in time`

**Notes** The supervisor drops the session and reconnects.

### `discord.library-missing`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** Retryable: No. The engine answered `getGame` with `-32601`: the extension lacks the
`library` permission, or core is older than v0.1.0-beta.10. A `-32601` from `getPresenceText`
alone never sets it.

**Events** Reported as the `problem` of [`status`](methods.md#status) and
[`statusChanged`](methods.md#statuschanged), ahead of every other problem.

**Example** `{"code":"discord.library-missing","message":"the engine refuses getGame and getPresenceText (-32601): grant the library permission or update Lapis"}`

**Notes** The failed call is not retried and nothing is shown for runs (the browsing presence
still shows when no run is live). Later triggers still ask, and only a successful `getGame`
clears it, with a `statusChanged` (a successful `getPresenceText` does not). The user grants the `library` permission or updates Lapis; both normally
reinstall or update the extension, which restarts the sidecar anyway.
