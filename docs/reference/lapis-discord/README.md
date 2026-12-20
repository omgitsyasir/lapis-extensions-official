# `lapis-discord`

Discord Rich Presence for Lapis (ROADMAP D11, P8-ext-01): shows what you play on your Discord
profile through the local Discord client's IPC, with defaults for all games, per-game
overrides of every option, privacy levels and rules.

## Status

0.1.0-beta.6: connection/handshake failures (while a local Discord endpoint is detected) and
Discord's `SET_ACTIVITY` rejections are reported as the `status` problem; a handshake timeout is
`discord.handshake`. A handshake timeout on a valid application id usually means the Discord
application has not enabled the Discord Social SDK in the Developer Portal.

0.1.0-beta.4: a `Service` package that needs a host of lapis-core v0.1.0-beta.11 or later. The sidecar binary
(`lapis-discord`, `src/main.rs`) plus its library (`publish = false`) serves the protocol v1
Service wire on stdin and stdout ([methods.md](methods.md)) on the stamped contract
`p8-service-context`: `initialize` with host params, `hostParamsChanged`, the run `event`s, the
`getGame` / `getPresenceText` requests, `status` / `statusChanged` and `shutdown`. It is tested
against every Service fixture core publishes (`tests/core_fixtures_*.rs`) and a fake engine.
The manifests (kind `Service`, permission `library`, `service.events`, both settings schemas
inline) are described in [manifest.md](manifest.md); `just package lapis-discord <platform>`
packs it and the tag `lapis-discord-v*` releases it.

Only the device actually playing posts: the engine sends run events of this device only.

## Process and environment

One process, started by the engine with a cleared environment; it serves stdin and stdout until
`shutdown` or the end of stdin, clears the Discord activity (at most 5 s) and exits 0.
Diagnostics go to stderr as `lapis-discord: <line>` with ids, event types, error codes and
counts only (never host params, settings values, titles, rich-presence text or artwork URLs).

### `LAPIS_EXTENSION_CONFIG`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** n/a: not set, missing, unreadable, over 1 MiB or not a JSON object reads as `{}`
(the defaults), with one stderr line when the file is there but unusable.

**Events** n/a

**Example** `LAPIS_EXTENSION_CONFIG=<dataDir>/.lapis/extension-config.json`

**Notes** The extension config: the defaults for all games ([settings.md](settings.md)), read
once at start as the first settings layer under every game's `getGame.settings`. Core restarts
the service when it changes.

### `LAPIS_EXTENSION_KIND`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** n/a: anything but `Service` (or unset) only writes one stderr line; the Service
protocol is served anyway.

**Events** n/a

**Example** `LAPIS_EXTENSION_KIND=Service`

**Notes** Set by core for long-lived sidecars.

### `DISPLAY`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** n/a: Linux only. Unset or empty: the X11 probe tries `:0`. No reachable X server
means focus and idle are unknown (never hides).

**Events** n/a

**Example** `DISPLAY=:0`

**Notes** The X11 display of the focus and idle probe (see [Focus and idle](#focus-and-idle)).
Core clears the environment of sidecars (Q5), so `:0` with `$HOME/.Xauthority` (x11rb reads
`XAUTHORITY`, else `HOME`) is the usual path.

## Host params

`initialize.hostParams` and `hostParamsChanged {hostParams}` (the whole object each time, never
a restart): `applicationId` (the host's Discord application), `launcherVisible` (the launcher window is shown; gates the
browsing presence with the input-idle check) and `language` (engine-supplied BCP 47 UI language; presence text is requested in
it, `en` when absent). Unknown members are ignored, a mistyped member reads as its default.
Host params are never logged. Details: [methods.md](methods.md#initialize).

## Which run is shown and engine requests

The newest live run whose game is known is shown; when it ends the next one is; with no live
run the browsing presence may show. The service reads each game with `getGame` (at most one in
flight per game, retried after 15, 60 and 300 s while it has no facts) and its Steam
localization with `getPresenceText` (retried after 15, 60 and 300 s on `null`), at most 20
requests a second, with its own string ids. `gameChanged` reads the game and its text again.
`-32601` from `getGame` means no `library` permission
([`discord.library-missing`](errors.md#discordlibrary-missing)); from `getPresenceText` it only
turns presence text off. Details:
[methods.md](methods.md#requests-to-the-engine) and
[methods.md](methods.md#which-run-is-shown).

Mapping of `getGame`: `title`, `tags`, `collections` and `platform` directly; art from
`artwork.{cover,hero,icon,logo}.url` only when it starts with `https://` (the local `path` is
never used); links: the first `store` and the first `website` (`other` and unknown kinds
ignored); `providerIds.steam` (digits, fits `u32`) is the Steam app id (the PCGamingWiki
button uses it); `achievements` `{unlocked, total}`; `device.name` is the device;
`playtime.totalSeconds` plus the live run so far is the total playtime; `settings` is the game
layer over the config file. Run attribute `private` exactly `"true"` plays privately.

## Focus and idle

`hideUnfocused` and `idleHideMinutes` need the foreground process and the idle time. The probe
is read every 2 s, on a blocking thread with a 1 s limit, only while the shown run's settings
use one of them. Unknown never hides.

- Windows (winsafe): `GetForegroundWindow` and `GetWindowThreadProcessId` give the foreground
  pid; `GetLastInputInfo` against `GetTickCount64` the idle time (correct across the 49.7-day
  tick wrap).
- Linux, X11 (x11rb, pure Rust, no libxcb): the root window's `_NET_ACTIVE_WINDOW`, then that
  window's `_NET_WM_PID`; idle from the MIT-SCREEN-SAVER extension. The display is `DISPLAY`,
  else `:0`, authorized by `XAUTHORITY` or `$HOME/.Xauthority`. Any error drops the connection;
  a reconnect is tried at most once a minute. On Wayland (native windows, or an XWayland
  cookie under `/run/user` that is not found) and without an X server, focus and idle are
  unknown.
- Other platforms: unknown.

The run is focused when the foreground pid is one of the run's `pids` (from `runStarted` and
`runPidsChanged`). Focus is unknown when the pid is unknown, the run has no pids, or its pids
are stale after `eventsDropped` (until the next `runPidsChanged`). Known limit (Q7): a game
started through a store client (Steam, Epic, ...) is not among the run's pids, so
`hideUnfocused` (off by default) cannot follow it.

## What the library does

| Module | Purpose |
| :--- | :--- |
| `wire` | The Service wire: framing (lines up to 8 MiB), `initialize`, `status`, the notifications, `statusChanged`, and the engine client (`wire::engine_calls`: ids, 20/s, timeouts, retries). |
| `contract` | The only code that knows the contract's member names (core v0.1.0-beta.11): `event` params (`contract::events`), the `getGame` and `getPresenceText` results, the request names and the engine's error codes. |
| `service` | `state` (live runs, games, selection), `mapping` (engine values to presence inputs), `fetch` (requests and retries), `driver` (the one task that owns the state and the supervisor), `status`, `clock`. |
| `focus` | `FocusProbe`, the Windows and Linux probes, `NoProbe`, and the focus and idle policy. |
| `ipc::frame` | Discord IPC framing: little-endian `u32` opcode, `u32` length, UTF-8 JSON. Opcodes Handshake 0, Frame 1, Close 2, Ping 3, Pong 4; frames over 64 KiB are rejected before reading the body. |
| `ipc::endpoint` | Endpoint discovery and `connect()`. |
| `ipc::client` | `IpcClient`: handshake `{v: 1, client_id}` then `READY`; `SET_ACTIVITY` with a UUID v4 nonce, matched to its reply; PING answered with PONG. Handshake and command timeouts are 10 s. |
| `ipc::supervisor` | `Supervisor`: keeps the desired presence on Discord, reconnecting as needed. |
| `presence::settings` | The internal model: `Settings` (defaults) and `GameOverrides` (per game); `settings_merge::effective` merges them. |
| `presence::settings_wire` | The stored format (the launcher's keys) to `Settings`: `parse_layers(config, game)` gives `EffectiveSettings` (settings plus the game's `applicationId`). |
| `presence::host` | `HostParams`: `applicationId`, `launcherVisible`, `language`. |
| `presence::input` | `GameFacts`, `RunState`, `Localization`: what the service fills from the engine. |
| `presence::privacy`, `template`, `steam`, `activity`, `build` | The mapping from settings and inputs to a Discord activity (`build_effective`; `build` merges the model first). |

## IPC endpoints and reconnect

- Windows: the named pipes `\\?\pipe\discord-ipc-0` to `discord-ipc-9`.
- Unix: for each base folder (`$XDG_RUNTIME_DIR`, `$TMPDIR`, `$TMP`, `$TEMP`, then `/tmp`;
  unset ones skipped, duplicates removed), for each sub-folder (none,
  `app/com.discordapp.Discord`, `snap.discord`, `.flatpak/com.discordapp.Discord/xdg-run`,
  `.flatpak/dev.vencord.Vesktop/xdg-run`), the sockets `discord-ipc-0` to `discord-ipc-9`.
  The first that answers wins. When `XDG_RUNTIME_DIR` is unset or empty (core starts sidecars
  with a cleared environment), `/run/user/<uid>` comes first, the uid read from the `Uid:` line
  of `/proc/self/status`.

The `Supervisor` task takes `set(Some(PresencePlan))` or `set(None)`:

- It connects with the plan's application id; when Discord is not running it retries after
  1, 2, 4, 8, 16, then every 30 s, and resets the backoff after a successful connect. Updates
  that arrive during a wait are recorded but do not start an attempt early.
- After a connect or reconnect it re-sends the current activity. If Discord quits, it
  reconnects and re-sends.
- A different application id (for example a per-game id) closes the session and reconnects
  with the new id.
- `None` clears the activity (`activity: null`) while connected; while disconnected it does
  not try to connect.
- Updates are coalesced: only the latest is sent.
- An `ERROR` reply (`discord.rejected`) keeps the session; that activity is not retried.
- `shutdown()` clears the activity and closes the session.

## Settings

The stored settings are the launcher's `DiscordSettings` keys: the extension config holds the
defaults for all games (`extensions/lapis-discord/config.schema.json`), each game's settings
hold its own values (`extensions/lapis-discord/game-settings.schema.json`; `{}` inherits
everything). `parse_layers` reads them key by key: unknown keys are ignored and an unparseable
value counts as unset, so a game value wins, else the config value, else the default. Every
key, its shape, default and internal field: [settings.md](settings.md) and
[settings-card.md](settings-card.md). How a Steam `#token` becomes the status text, with a
shared case table: [presence-text.md](presence-text.md).

Validation of the internal model (`discord.invalid-setting`): templates at most 512
characters, at most 2 buttons, a custom label 1 to 32 characters, a custom URL https and at
most 512 bytes, at most 64 rules, idle minutes at least 1, an application id of 17 to 20
digits. `parse_layers` never produces a model that fails it.

## Templates

`line1`, `line2`, `largeImageText` and `smallImageText` take these variables:

| Variable | Value |
| :--- | :--- |
| `{title}` | The game title. |
| `{status}` | The Steam status text (see below). |
| `{field:<key>}` | A rich-presence value the field filter allows. |
| `{achievements}` | `12/40`. |
| `{playtime}` | Total playtime: `34 h`, or `45 min` under an hour. |
| `{session}` | This session: `1 h 05 min`, or `5 min` under an hour. |
| `{platform}` | The game's platform. |
| `{device}` | This device's name. |

`{{` and `}}` are literal braces. An unknown variable renders verbatim. A variable without a
value renders empty; then repeated whitespace collapses, a separator directly after another is
dropped, and separators (`·`, `-`, `|`) at either end are trimmed. A line under 2 characters is
left out; a longer one is cut to 128 characters with `…`.

## Privacy

The privacy in effect is `off` when presence is disabled, the run is played privately or hidden
from the HUD (run attributes), `hideAdult` is on and the game has a `nsfw` or `adult` tag
(trimmed, Unicode lowercase), `hideUnfocused` is on and the game is known to be unfocused, or the
idle limit (`idleHideMinutes`) is reached. Unknown focus (no game process known, or focus cannot
be read) never hides; only processes Lapis started count, so a game started through a store
client (Steam, Epic, ...) is never seen as focused and `hideUnfocused` cannot hide it reliably. Otherwise it is the most private of `privacy` and every matching rule (tags match
ignoring case with Unicode lowercase, collections exactly). `full < gameOnly < generic < off`.

| Level | Shows |
| :--- | :--- |
| `full` | Lines 1 and 2, art, timer, party, buttons, clickable links, achievement flash. |
| `gameOnly` | The title (as the name, where a line equal to it is dropped; with `name: lapis` or `memberList: appName`, in line 1), the large image, the small image (Lapis logo or platform icon; never the device) and the session timer. No line 2, fields, party, buttons, links, playtime or flash. |
| `generic` | "Playing a game", the Lapis logo asset, the session timer. Never the title (not in name or image text), no art, party or buttons. Always the host's application id, never the per-game one (a per-game application would make Discord show the game's name); without a host id there is no presence (`discord.application-id-missing`). |

Before building, `presence::redact` removes every input the level may not show (one central
place): `gameOnly` keeps only the title, art and platform of the game and the run start;
`generic` keeps only the run start. `tests/privacy_leak.rs` feeds marker strings through every
input and option and checks the outgoing payload and application id.
| `off` | Nothing (`NoPlan::PrivacyOff`). |

With `full`, `achievementFlashSeconds` replaces line 2 with `Achievement unlocked: <name>`
for that many seconds after an unlock. `timer`: `session` sets `timestamps.start` (Unix
seconds) to the run start; `none` sets no timestamps; `total` sets none and appends
` · <playtime> played` to line 2 (or makes it line 2 when empty).

## Steam rich presence

Formatted the way the Steam client does it:

- `steam_display` names a localization token (`#Status_Main`). Without it, the plain `status`
  key is the status.
- In a token's text, `%key%` is replaced by that rich-presence value (keys ignore case); a `%...%` span that is not a valid key (`A-Za-z0-9_`) stays literal.
- A `{...}` segment first gets its `%key%` values filled in, then is looked up as a token,
  recursively (for example `{#Status_%gamemode%}`).
- Token lookup ignores case and tries the user's language, then English.
- A missing token or key, a token with empty text, a cycle, or more than 8 nested tokens leaves the status unresolved;
  `unresolved` then hides it (`hide`), shows `fallbackText` (`fallback`), or shows the raw
  `steam_display` value (`raw`).

The localization comes from the engine's `getPresenceText` in the host language (provided by a
metadata provider such as meta-steam's `presenceText`); until it answers, tokens are unresolved.

Field filter (`steamFields`): `none` gives no Steam data at all (no `{status}` either);
`status` gives `{status}` only; `keys` also allows `{field:<key>}` for the keys in `steamKeys`.
`steam_*` keys are never fields, except `steam_display`, which gives the status text.

Party: the run's party size and max when both are known and `1 <= size <= max`; else
`steam_player_group_size` when a max is known; otherwise none.

## Images

Discord cannot show local files, so only remote `https://` URLs (at most 512 bytes) from the
game's metadata are sent; local paths, `file:` and `http:` URLs never are. The large image
tries the chosen art, then cover, hero, icon and logo, then the Discord application's `lapis`
asset. Small image (`smallImage`): `lapis` is the `lapis` asset with `smallImageText`; `platform` is
the asset `platform-<platform>` (lowercase, spaces as `-`) with the platform as hover text;
`device` is the `device` asset with the device name; `none` shows nothing. The asset keys are
constants in `src/presence/build_parts.rs` and must exist in the Discord application.

## Buttons and links

`buttons`: `store` uses the store link, `website` the website, `pcgamingwiki` the PCGamingWiki link or,
with a Steam app id, `https://www.pcgamingwiki.com/api/appid.php?appid=<id>`; `custom` its own
label and URL. A button without a link is skipped; at most 2 are sent. Labels are
`Store page`, `Website`, `PCGamingWiki`. Button URLs: https, at most 512 bytes.

`clickable`: `title`, `line2` or `art` sets `details_url`, `state_url` or `large_url` to the store link (else the website), https only and at most 256 characters.

## Header and application id

TODO (research result applied, to be confirmed in the client): Discord honors `activity.name`
over IPC, so with `name: game` the card says "Playing ‹title›" (`activity.name`, 1 to
128 characters). `memberList` sets `status_display_type`: `name` 0 (the name, which is the title),
`line1` 2 (details) when line 1 is not empty, `line2` 1 (state) when line 2 is not empty,
otherwise 0; `appName` 0 with the name left out, so Discord shows the application's name.
`name: lapis` and `generic` leave both out. When the name is the title, a rendered line 1 or
line 2 whose text equals it is dropped (with its clickable link), so the card never shows the
title twice; this is why the defaults are line 1 `{status}` and an empty line 2 (since
2026-12-16). This mapping lives in one function
(`header_fields`) in case Discord changes it.

No Discord application id is compiled in. The id in effect is the game's own
`applicationId`, else the host param `applicationId` from `HostParams` (`hostParams` in
`initialize` and `hostParamsChanged`; unknown keys ignored, an invalid id counts as absent and
is reported as `discord.invalid-setting` in `status`), else none: then `build` / `build_effective`
(at `generic` only the host's id counts)
returns `NoPlan::ApplicationIdMissing` (`discord.application-id-missing`).

## Live smoke test

`tests/live_discord.rs` talks to the real Discord client. It is `#[ignore]`, so `just verify`
never runs it. With Discord open:

```sh
LAPIS_DISCORD_APP_ID=<application id> cargo test -p lapis-discord --test live_discord -- --ignored --nocapture
```

(PowerShell: `$env:LAPIS_DISCORD_APP_ID = '<application id>'` first.) It connects through
`endpoint::connect`, sets an activity named `Lapis smoke test` with a details line, waits 5 s
and clears it. Without `LAPIS_DISCORD_APP_ID` it prints a message and passes without
connecting.

`tests/live_focus.rs` (also `#[ignore]`, offline, no keys) prints this desktop's foreground pid
and idle seconds through the real probe:

```sh
cargo test -p lapis-discord --test live_focus -- --ignored --nocapture
```
