# `lapis-discord`

Discord Rich Presence for Lapis (ROADMAP D11, P8-ext-01): shows what you play on your Discord
profile through the local Discord client's IPC, with defaults for all games, per-game
overrides of every option, privacy levels and rules.

## Status

Part A, library only: `extensions/lapis-discord` is a Rust library crate (`publish = false`).
There is no manifest, no sidecar binary, no package and no release yet. It will ship as a
bundled `Service` extension once core v0.1.0-beta.10 delivers the P8 contract:

- per-game extension settings (P8-core-01),
- run events for services, subscribed through the manifest's `service.events` (P8-core-02;
  declared in beta.9, delivered in beta.10) — TODO, planned,
- run attributes such as "play privately" (P8-core-03),
- host params for any kind: `hostParams` in `initialize` and the `hostParamsChanged`
  notification (P8-core-03) — TODO, planned.

Only the device actually playing posts: the wire will act only on this device's run events.
The planned wire (methods, notifications, config location, error envelope) is TODO; none of
it is a surface yet, so the only surfaces are the [error codes](errors.md).

## What the library does

| Module | Purpose |
| :--- | :--- |
| `ipc::frame` | Discord IPC framing: little-endian `u32` opcode, `u32` length, UTF-8 JSON. Opcodes Handshake 0, Frame 1, Close 2, Ping 3, Pong 4; frames over 64 KiB are rejected before reading the body. |
| `ipc::endpoint` | Endpoint discovery and `connect()`. |
| `ipc::client` | `IpcClient`: handshake `{v: 1, client_id}` then `READY`; `SET_ACTIVITY` with a UUID v4 nonce, matched to its reply; PING answered with PONG. Handshake and command timeouts are 10 s. |
| `ipc::supervisor` | `Supervisor`: keeps the desired presence on Discord, reconnecting as needed. |
| `presence::settings` | `Settings` (defaults) and `GameOverrides` (per game); `settings_merge::effective` merges them. |
| `presence::host` | `HostParams` (planned host params). |
| `presence::input` | `GameFacts`, `RunState`, `Localization`: what the wire will fill from core. |
| `presence::privacy`, `template`, `steam`, `activity`, `build` | The mapping from settings and inputs to a Discord activity. |

## IPC endpoints and reconnect

- Windows: the named pipes `\\?\pipe\discord-ipc-0` to `discord-ipc-9`.
- Unix: for each base folder (`$XDG_RUNTIME_DIR`, `$TMPDIR`, `$TMP`, `$TEMP`, then `/tmp`;
  unset ones skipped, duplicates removed), for each sub-folder (none,
  `app/com.discordapp.Discord`, `snap.discord`, `.flatpak/com.discordapp.Discord/xdg-run`,
  `.flatpak/dev.vencord.Vesktop/xdg-run`), the sockets `discord-ipc-0` to `discord-ipc-9`.
  The first that answers wins.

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

Every option of ROADMAP P8 with its default. JSON keys are camelCase; unknown keys are
ignored. Every option can be overridden per game (`GameOverrides`: absent means "Use default",
and `GameOverrides::reset` is "Reset to default").

| Name | Type | Default | Per-game override |
| :--- | :--- | :--- | :--- |
| `enabled` | bool | `true` | yes |
| `privacy` | `full` \| `gameOnly` \| `generic` \| `off` | `full` | yes |
| `rules` | list of `{match: {tag} \| {collection}, privacy}`, at most 64 | empty | yes |
| `hideNsfw` | bool: hide games tagged `nsfw` or `adult` | `false` | yes |
| `hideWhenUnfocused` | bool | `false` | yes |
| `hideAfterIdleMinutes` | number of at least 1, or `null` (off) | `null` | yes (`null` turns it off) |
| `statusTextSource` | `gameTitle` \| `line1` \| `line2` \| `appName` | `gameTitle` | yes |
| `line1` | template, at most 512 bytes | `{status}` | yes |
| `line2` | template, at most 512 bytes | empty | yes |
| `steamFields` | `none` \| `statusOnly` \| `{keys: [...]}` | `statusOnly` | yes |
| `unresolvedToken` | `hide` \| `fallback` \| `raw` | `fallback` | yes |
| `fallbackText` | text, at most 512 bytes | `In game` | yes |
| `achievementFlashSeconds` | number or `null` (off) | `null` | yes (`null` turns it off) |
| `showParty` | bool | `true` | yes |
| `timer` | `sessionElapsed` \| `none` \| `totalPlaytime` | `sessionElapsed` | yes |
| `largeImage` | `cover` \| `hero` \| `icon` \| `logo` | `cover` | yes |
| `smallImage` | `lapisLogo` \| `platformIcon` \| `device` \| `none` | `lapisLogo` | yes |
| `largeImageText` | template | `{title}` | yes |
| `smallImageText` | template | `Lapis` | yes |
| `clickableTitle` | bool | `false` | yes |
| `clickableLine2` | bool | `false` | yes |
| `clickableArt` | bool | `false` | yes |
| `buttons` | list of `storePage` \| `website` \| `pcGamingWiki` \| `{custom: {label, url}}`, at most 2 | `[storePage]` | yes |
| `name` | `gameIfPossible` \| `lapis` | `gameIfPossible` | yes |
| `browsingLibrary` | bool: "Browsing library" presence while the launcher is idle | `false` | yes |
| `discordApplicationId` | 17 to 20 digits | none | per game only |

Validation (`discord.invalid-setting`): templates at most 512 bytes, at most 2 buttons, a
custom label 1 to 32 characters, a custom URL https and at most 512 bytes, at most 64 rules,
`hideAfterIdleMinutes` at least 1, an application id of 17 to 20 digits.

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
from the HUD (run attributes), `hideNsfw` is on and the game has a `nsfw` or `adult` tag
(trimmed, Unicode lowercase), `hideWhenUnfocused` is on and the game is not focused, or the idle limit
is reached. Otherwise it is the most private of `privacy` and every matching rule (tags match
ignoring case with Unicode lowercase, collections exactly). `full < gameOnly < generic < off`.

| Level | Shows |
| :--- | :--- |
| `full` | Lines 1 and 2, art, timer, party, buttons, clickable links, achievement flash. |
| `gameOnly` | The title (as the name, where a line equal to it is dropped; with `name: lapis` or `statusTextSource: appName`, in line 1), the large image, the small image (Lapis logo or platform icon; never the device) and the session timer. No line 2, fields, party, buttons, links, playtime or flash. |
| `generic` | "Playing a game", the Lapis logo asset, the session timer. Never the title (not in name or image text), no art, party or buttons. Always the host's application id, never the per-game one (a per-game application would make Discord show the game's name); without a host id there is no presence (`discord.application-id-missing`). |

Before building, `presence::redact` removes every input the level may not show (one central
place): `gameOnly` keeps only the title, art and platform of the game and the run start;
`generic` keeps only the run start. `tests/privacy_leak.rs` feeds marker strings through every
input and option and checks the outgoing payload and application id.
| `off` | Nothing (`NoPlan::PrivacyOff`). |

With `full`, `achievementFlashSeconds` replaces line 2 with `Achievement unlocked: <name>`
for that many seconds after an unlock. `timer`: `sessionElapsed` sets `timestamps.start` (Unix
seconds) to the run start; `none` sets no timestamps; `totalPlaytime` sets none and appends
` · <playtime> played` to line 2 (or makes it line 2 when empty).

## Steam rich presence

Formatted the way the Steam client does it:

- `steam_display` names a localization token (`#Status_Main`). Without it, the plain `status`
  key is the status.
- In a token's text, `%key%` is replaced by that rich-presence value (keys ignore case).
- A `{...}` segment first gets its `%key%` values filled in, then is looked up as a token,
  recursively (for example `{#Status_%gamemode%}`).
- Token lookup ignores case and tries the user's language, then English.
- A missing token or key, a cycle, or more than 8 nested tokens leaves the status unresolved;
  `unresolvedToken` then hides it, shows `fallbackText`, or shows the raw `steam_display`
  value.

Where the localization text comes from (meta-steam, emulator files) is TODO (wire part).

Field filter (`steamFields`): `none` gives no Steam data at all (no `{status}` either);
`statusOnly` gives `{status}` only; `{keys: [...]}` also allows `{field:<key>}` for those keys.
`steam_*` keys are never fields, except `steam_display`, which gives the status text.

Party: the run's party size and max when both are known and `1 <= size <= max`; else
`steam_player_group_size` when a max is known; otherwise none.

## Images

Discord cannot show local files, so only remote `https://` URLs (at most 512 bytes) from the
game's metadata are sent; local paths, `file:` and `http:` URLs never are. The large image
tries the chosen art, then cover, hero, icon and logo, then the Discord application's `lapis`
asset. Small image: `lapisLogo` is the `lapis` asset with `smallImageText`; `platformIcon` is
the asset `platform-<platform>` (lowercase, spaces as `-`) with the platform as hover text;
`device` is the `device` asset with the device name; `none` shows nothing. The asset keys are
constants in `src/presence/build_parts.rs` and must exist in the Discord application.

## Buttons and links

`storePage` uses the store link, `website` the website, `pcGamingWiki` the PCGamingWiki link or,
with a Steam app id, `https://www.pcgamingwiki.com/api/appid.php?appid=<id>`; `custom` its own
label and URL. A button without a link is skipped; at most 2 are sent. Labels are
`Store page`, `Website`, `PCGamingWiki`. Button URLs: https, at most 512 bytes.

`clickableTitle`, `clickableLine2` and `clickableArt` set `details_url`, `state_url` and
`large_url` to the store link (else the website), https only and at most 256 characters.

## Header and application id

TODO (research result applied, to be confirmed in the client): Discord honors `activity.name`
over IPC, so with `name: gameIfPossible` the card says "Playing ‹title›" (`activity.name`, 1 to
128 characters). `statusTextSource` sets `status_display_type`: `gameTitle` 0 (the name, which is the title),
`line1` 2 (details) when line 1 is not empty, `line2` 1 (state) when line 2 is not empty,
otherwise 0; `appName` 0 with the name left out, so Discord shows the application's name.
`name: lapis` and `generic` leave both out. When the name is the title, a rendered line 1 or
line 2 whose text equals it is dropped (with its clickable link), so the card never shows the
title twice; this is why the defaults are line 1 `{status}` and an empty line 2 (since
2026-12-16). This mapping lives in one function
(`header_fields`) in case Discord changes it.

No Discord application id is compiled in. The id in effect is the per-game
`discordApplicationId`, else the host's `discordApplicationId` from `HostParams` (planned:
`hostParams` in `initialize` and `hostParamsChanged`, core beta.10; unknown keys ignored, an
invalid id counts as absent and `HostParams::check` reports it), else none: then `build`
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
