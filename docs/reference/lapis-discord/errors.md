# `lapis-discord` errors

Every failure is a `DiscordError { code, message }` (`src/error.rs`). The JSON-RPC envelope is
TODO until the sidecar wire (after core v0.1.0-beta.10); presumably `-32000` with `data.code`, as
in the other extensions. Codes are kebab-case because the sidecar protocol requires `data.code`
to match `^[a-z0-9][a-z0-9._-]{0,63}$`. Messages never contain secrets and are cut to 2 KiB.
`ErrorCode::retryable` is true for `discord.not-running`, `discord.closed` and `discord.io`.

### `discord.not-running`

**Since** 0.1.0 (unreleased)

**Params** n/a

**Result** n/a

**Errors** Retryable: Yes. No IPC endpoint answered: no `\\?\pipe\discord-ipc-0..9` pipe on Windows, no `discord-ipc-0..9` socket under the runtime, temp, Snap or Flatpak folders elsewhere.

**Events** n/a

**Example** `discord.not-running: no Discord IPC endpoint answered; is Discord running?`

**Notes** Not shown to the user while the supervisor retries (1, 2, 4, 8, 16, then every 30 s). The future `status` may report it.

### `discord.handshake`

**Since** 0.1.0 (unreleased)

**Params** n/a

**Result** n/a

**Errors** Retryable: No. The application id is not 17 to 20 digits (checked before anything is sent), or Discord answered the handshake with an `ERROR` event.

**Events** n/a

**Example** `discord.handshake: the Discord application id must be 17 to 20 digits`

**Notes** Discord usually rejects an unknown application id by closing the connection instead (`discord.closed` with code 4000).

### `discord.protocol`

**Since** 0.1.0 (unreleased)

**Params** n/a

**Result** n/a

**Errors** Retryable: No. A frame with an unknown opcode, a length over 64 KiB (rejected before reading the body), or a body that is not JSON; also a frame of ours that would be over 64 KiB.

**Events** n/a

**Example** `discord.protocol: unknown opcode 9`

**Notes** The supervisor drops the session and reconnects.

### `discord.closed`

**Since** 0.1.0 (unreleased)

**Params** n/a

**Result** n/a

**Errors** Retryable: Yes. Discord sent a `CLOSE` frame or the stream ended. The message carries Discord's close code and message when given.

**Events** n/a

**Example** `discord.closed: Discord closed the connection (4000): Invalid Client ID`

**Notes** Discord quitting or restarting gives this; the supervisor reconnects with backoff and re-sends the current activity.

### `discord.rejected`

**Since** 0.1.0 (unreleased)

**Params** n/a

**Result** n/a

**Errors** Retryable: No. Discord answered `SET_ACTIVITY` with an `ERROR` event; the message is Discord's.

**Events** n/a

**Example** `discord.rejected: Discord error 4000: child "activity" fails because ...`

**Notes** The supervisor keeps the session and does not retry the same activity; the next update is sent normally.

### `discord.invalid-setting`

**Since** 0.1.0 (unreleased)

**Params** n/a

**Result** n/a

**Errors** Retryable: No. `Settings::validate` / `GameOverrides::validate`: a template over 512 characters, more than 2 buttons, a custom button label outside 1 to 32 characters or a URL that is not https or over 512 bytes, more than 64 rules, idle minutes of 0 (internal model; the stored-format parser treats it as unset), or a per-game `applicationId` that is not 17 to 20 digits. `HostParams::check` reports an invalid host `applicationId` the same way (the id then counts as absent).

**Events** n/a

**Example** `discord.invalid-setting: at most 2 buttons`

**Notes** The future settings UI (P8-launcher-01) shows it next to the field.

### `discord.application-id-missing`

**Since** 0.1.0 (unreleased)

**Params** n/a

**Result** n/a

**Errors** Retryable: No. `build` / `build_effective` found neither a per-game `applicationId` (not used at privacy `generic`) nor a valid host `applicationId` (`NoPlan::ApplicationIdMissing`; `NoPlan::error` gives this code). No application id is compiled in.

**Events** n/a

**Example** `discord.application-id-missing: no Discord application id: set one for the game or let the host provide one`

**Notes** Set a per-game id, or have the host pass `applicationId` in its host params (planned for core beta.10).

### `discord.io`

**Since** 0.1.0 (unreleased)

**Params** n/a

**Result** n/a

**Errors** Retryable: Yes. An I/O error on the pipe or socket, or Discord did not answer the handshake or a command within 10 s.

**Events** n/a

**Example** `discord.io: Discord did not answer SET_ACTIVITY in time`

**Notes** The supervisor drops the session and reconnects.
