# `lapis-discord` manifest

`extensions/lapis-discord/lapis-extension.windows.json` and `lapis-extension.linux.json`
(schema version 2). They differ only in `platforms` and `entryPoints`; `version` equals the
crate's. `configSchema` and `gameSettingsSchema` are verbatim copies of
[`config.schema.json`](../../../extensions/lapis-discord/config.schema.json) and
[`game-settings.schema.json`](../../../extensions/lapis-discord/game-settings.schema.json)
(the sources; a test keeps them equal), both inline as core reads them ([manifest
reference][manifest-doc], [schema]). `provides` is `["service:discord"]`: core lists a `Service`
only when it provides a `service:<key>` capability, and without one does not list or start it
([lapis-extension-package.md][package], section Service). 0.1.0-beta.1 and 0.1.0-beta.2 had
none and never started for this reason. `lapis-extpack` adds `files` with a BLAKE3 hash per file at pack time; packages are
unsigned ([lapis-extension-package.md][package]). `tests/manifest.rs` reads both templates with
lapis-core's own `ExtensionManifest` at the pinned tag v0.1.0-beta.11 and checks both schemas
with `check_config_schema` and `check_game_settings_schema`.

```json
{
  "schemaVersion": 2,
  "id": "lapis-discord",
  "version": "0.1.0-beta.4",
  "kind": "Service",
  "displayName": "Discord Rich Presence",
  "provides": ["service:discord"],
  "permissions": ["library"],
  "platforms": ["windows"],
  "entryPoints": ["bin/lapis-discord.exe"],
  "configSchema": {"type": "object", "properties": {"enabled": {"type": "boolean", "default": true}, "...": {}}},
  "gameSettingsSchema": {"type": "object", "properties": {"applicationId": {"type": "string"}, "...": {}}},
  "service": {"start": "open", "events": ["runStarted", "runEnded", "runPidsChanged", "runAttributesChanged", "richPresence", "achievementUnlocked", "gameChanged", "gameExtensionSettingsChanged"]}
}
```

(Both schemas shortened; their keys are in [settings.md](settings.md) and
[settings-card.md](settings-card.md).)

There is no `network` permission: the service talks only to the engine (stdin and stdout) and
to the local Discord client over its IPC pipe or socket, never to the internet. A packed
manifest of kind `Service` with the `library` permission and `gameSettingsSchema` needs a
`lapis-extpack` and a core of v0.1.0-beta.10 or later.
From 0.1.0-beta.4 the schemas type two settings as `["integer", "null"]`, so the package needs
a host of core 0.1.0-beta.11 or later.

### `Service`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `"kind": "Service"`

**Notes** A long-lived sidecar the engine starts with `LAPIS_EXTENSION_KIND=Service` ([sidecar] "Long-lived sidecars (Service)"); `service.start` is `open`, so it starts when the engine opens (and when the extension is enabled) and stops at `shutdown`. Its wire is in [methods.md](methods.md).

### `service:discord`

**Since** 0.1.0-beta.3

**Params** n/a

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `"provides": ["service:discord"]`

**Notes** The capability that makes core list and start this `Service` ([package], section Service).

### `library`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `"permissions": ["library"]`

**Notes** Lets the service hear the `event`s listed in `service.events` and call `getGame` and `getPresenceText` ([sidecar] "Requests (Service to engine)"). Without it the engine answers both `-32601`, reported as [`discord.library-missing`](errors.md#discordlibrary-missing) (from `getGame`).

### `bin/lapis-discord`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `"entryPoints": ["bin/lapis-discord.exe"]` (Windows), `["bin/lapis-discord"]` (Linux)

**Notes** The sidecar binary, built from `src/main.rs`; `packaging/stage.{ps1,sh}` put it in `bin/` of the staged tree.

### `runStarted`

**Since** 0.1.0-beta.1

**Params** Required members `gameId`, `runId`, `pids`, `startedAtMs`; `attributes` optional.

**Result** n/a

**Errors** n/a

**Events** May change the presence and `statusChanged`.

**Example** `"service": {"events": [..., "runStarted", ...]}`

**Notes** Listed in `service.events`, so the engine delivers it as an [`event`](methods.md#event) of `type` `runStarted`. Effect: A run of this device is live: `getGame` for its game unless known. The members and parsing rules are in [methods.md](methods.md#event). `statsUpdated` is the one event core delivers that is not listed; `eventsDropped` is sent without being listed.

### `runEnded`

**Since** 0.1.0-beta.1

**Params** Required `gameId`, `runId`; `endedAtMs`, `sessionSeconds` optional.

**Result** n/a

**Errors** n/a

**Events** May change the presence and `statusChanged`.

**Example** `"service": {"events": [..., "runEnded", ...]}`

**Notes** Listed in `service.events`, so the engine delivers it as an [`event`](methods.md#event) of `type` `runEnded`. Effect: The run is removed; the next live run shows, or nothing or browsing. The members and parsing rules are in [methods.md](methods.md#event). `statsUpdated` is the one event core delivers that is not listed; `eventsDropped` is sent without being listed.

### `runPidsChanged`

**Since** 0.1.0-beta.1

**Params** Required `gameId`, `runId`, `pids`.

**Result** n/a

**Errors** n/a

**Events** May change the presence and `statusChanged`.

**Example** `"service": {"events": [..., "runPidsChanged", ...]}`

**Notes** Listed in `service.events`, so the engine delivers it as an [`event`](methods.md#event) of `type` `runPidsChanged`. Effect: The run's process set, for `hideUnfocused`. The members and parsing rules are in [methods.md](methods.md#event). `statsUpdated` is the one event core delivers that is not listed; `eventsDropped` is sent without being listed.

### `runAttributesChanged`

**Since** 0.1.0-beta.1

**Params** Required `gameId`, `runId`, `attributes`.

**Result** n/a

**Errors** n/a

**Events** May change the presence and `statusChanged`.

**Example** `"service": {"events": [..., "runAttributesChanged", ...]}`

**Notes** Listed in `service.events`, so the engine delivers it as an [`event`](methods.md#event) of `type` `runAttributesChanged`. Effect: `private` exactly `"true"` turns the presence off. The members and parsing rules are in [methods.md](methods.md#event). `statsUpdated` is the one event core delivers that is not listed; `eventsDropped` is sent without being listed.

### `richPresence`

**Since** 0.1.0-beta.1

**Params** Required `gameId`, `runId`; `platform`, `status`, `fields` optional.

**Result** n/a

**Errors** n/a

**Events** May change the presence and `statusChanged`.

**Example** `"service": {"events": [..., "richPresence", ...]}`

**Notes** Listed in `service.events`, so the engine delivers it as an [`event`](methods.md#event) of `type` `richPresence`. Effect: The rich-presence map the templates and Steam text read. The members and parsing rules are in [methods.md](methods.md#event). `statsUpdated` is the one event core delivers that is not listed; `eventsDropped` is sent without being listed.

### `achievementUnlocked`

**Since** 0.1.0-beta.1

**Params** Required `gameId`, `apiName`, `unlockedAtMs`; `displayName`, `source` optional.

**Result** n/a

**Errors** n/a

**Events** May change the presence and `statusChanged`.

**Example** `"service": {"events": [..., "achievementUnlocked", ...]}`

**Notes** Listed in `service.events`, so the engine delivers it as an [`event`](methods.md#event) of `type` `achievementUnlocked`. Effect: With `displayName`, the achievement flash (`achievementFlashSeconds`). The members and parsing rules are in [methods.md](methods.md#event). `statsUpdated` is the one event core delivers that is not listed; `eventsDropped` is sent without being listed.

### `gameChanged`

**Since** 0.1.0-beta.1

**Params** Required `gameId`.

**Result** n/a

**Errors** n/a

**Events** May change the presence and `statusChanged`.

**Example** `"service": {"events": [..., "gameChanged", ...]}`

**Notes** Listed in `service.events`, so the engine delivers it as an [`event`](methods.md#event) of `type` `gameChanged`. Effect: `getGame` and then `getPresenceText` again. The members and parsing rules are in [methods.md](methods.md#event). `statsUpdated` is the one event core delivers that is not listed; `eventsDropped` is sent without being listed.

### `gameExtensionSettingsChanged`

**Since** 0.1.0-beta.1

**Params** Required `gameId`.

**Result** n/a

**Errors** n/a

**Events** May change the presence and `statusChanged`.

**Example** `"service": {"events": [..., "gameExtensionSettingsChanged", ...]}`

**Notes** Listed in `service.events`, so the engine delivers it as an [`event`](methods.md#event) of `type` `gameExtensionSettingsChanged`. Effect: `getGame` again (its `settings` are this extension's settings for the game). The members and parsing rules are in [methods.md](methods.md#event). `statsUpdated` is the one event core delivers that is not listed; `eventsDropped` is sent without being listed.

[manifest-doc]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.11/docs/reference/manifest.md
[schema]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.11/protocol/v1/lapis-extension.schema.json
[package]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.11/protocol/v1/lapis-extension-package.md
[sidecar]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.11/protocol/v1/lapis-extension-sidecar.md
