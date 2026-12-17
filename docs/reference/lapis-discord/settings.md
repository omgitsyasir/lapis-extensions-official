# `lapis-discord` settings

The stored settings format is the launcher's `DiscordSettings` (lapis-launcher
`src/lib/discord-types.ts`): the same keys and value shapes in two places.

- The extension config holds the defaults for all games. Its schema is
  [`config.schema.json`](../../../extensions/lapis-discord/config.schema.json) (every key below
  except `applicationId`; defaults equal `Settings::default()`).
- Each game's settings hold that game's own values. Their schema is
  [`game-settings.schema.json`](../../../extensions/lapis-discord/game-settings.schema.json)
  (every key except `browsing`, plus `applicationId`; no defaults). `{}` inherits everything.

Both schemas pass lapis-core's own checker (`check_config_schema`,
`check_game_settings_schema`); the tests use lapis-domain at the pinned tag v0.1.0-beta.11.
Both are copied verbatim into the manifests as `configSchema` and `gameSettingsSchema`
([manifest.md](manifest.md)); a test keeps the copies equal.

`presence::settings_wire::parse_layers(config, game)` reads both into the internal `Settings`
model, key by key and tolerantly: unknown keys are ignored, and a value that does not map
(wrong type, unknown value, out of range, too long) counts as unset at that layer. So for
every key a game value wins, else the config value, else the default. `null` is a value only
for `idleHideMinutes` and `achievementFlashSeconds` (off); for every other key it counts as
unset. Since 0.1.0-beta.4 the schemas type those two keys as `["integer", "null"]` with a
`minimum` of 1 and a `maximum` (`idleHideMinutes` 1440, `achievementFlashSeconds` 300), so
beta.4 needs a host of core 0.1.0-beta.11 or later. lapis-discord reads a whole number above
the maximum as the maximum; 0, a negative or a fractional number counts as unset.

| Stored key | Internal (`Settings`) | Layers |
| :--- | :--- | :--- |
| `enabled` | `enabled` | both |
| `privacy` | `privacy` | both |
| `rules` | `rules` (`RuleMatch::Tag` / `Collection`) | both |
| `hideAdult` | `hide_nsfw` | both |
| `hideUnfocused` | `hide_when_unfocused` | both |
| `idleHideMinutes` | `hide_after_idle_minutes` | both |
| `memberList` | `status_text_source` | both |
| `line1`, `line2` | `line1`, `line2` (templates) | both |
| `steamFields` + `steamKeys` | `steam_fields` | both |
| `unresolved` | `unresolved_token` | both |
| `fallbackText` | `fallback_text` | both |
| `achievementFlashSeconds` | `achievement_flash_seconds` | both |
| `party` | `show_party` | both |
| `timer` | `timer` | both |
| `largeImage`, `largeImageText` | `large_image`, `large_image_text` | both |
| `smallImage`, `smallImageText` | `small_image`, `small_image_text` | both |
| `clickable` | `clickable_title` / `clickable_line2` / `clickable_art` | both |
| `buttons` | `buttons` | both |
| `name` | `name` | both |
| `applicationId` | `EffectiveSettings.application_id` | game only |
| `browsing` | `browsing_library` | config only |

Text, image, card and button keys are in [settings-card.md](settings-card.md).

### `applicationId`

**Since** 0.1.0-beta.1

**Params** string: a game's own Discord application id, 17 to 20 digits (schema pattern `^([0-9]{17,20})?$`). No default. Per game only (a `game-setting` key, not a config key).

**Result** n/a

**Errors** Empty, or anything else, counts as unset: the host param `applicationId` is used.

**Events** n/a

**Example** `{"applicationId": "123456789012345678"}`

**Notes** Internal `EffectiveSettings.application_id`. Ignored at privacy `generic` (a per-game application would make Discord show the game's name). Read from the game layer only; a config-layer value is never used, and a game value equal to the config's own `applicationId` is ignored as inherited: core's merged game settings carry the config's keys, and the launcher stores `applicationId: ""` with the defaults.

### `enabled`

**Since** 0.1.0-beta.1

**Params** bool. Default `true`. Per game: yes.

**Result** n/a

**Errors** An unparseable value counts as unset (falls back to the config value, then the default).

**Events** n/a

**Example** `{"enabled": false}`

**Notes** Internal `Settings.enabled`. Off: no presence at all.

### `privacy`

**Since** 0.1.0-beta.1

**Params** `full` | `gameOnly` | `generic` | `off`. Default `full`. Per game: yes.

**Result** n/a

**Errors** An unparseable value counts as unset (falls back to the config value, then the default).

**Events** n/a

**Example** `{"privacy": "gameOnly"}`

**Notes** Internal `Settings.privacy` (`Privacy`). Rules and run attributes can only make it more private.

### `rules`

**Since** 0.1.0-beta.1

**Params** List of `{kind: tag | collection, value: 1 to 128 characters, privacy}`. Default `[]`. Per game: yes.

**Result** n/a

**Errors** An unparseable value counts as unset (falls back to the config value, then the default).

**Events** n/a

**Example** `{"rules": [{"kind": "tag", "value": "Horror", "privacy": "off"}]}`

**Notes** Internal `Settings.rules`. Parsed item by item: an item with an unknown `kind` or `privacy`, a value that is not a string, empty after trimming or over 128 characters is skipped; the value is stored trimmed; the first 64 are kept. The launcher offers rules in the defaults only; lapis-discord also reads them per game.

### `hideAdult`

**Since** 0.1.0-beta.1

**Params** bool. Default `false`. Per game: yes.

**Result** n/a

**Errors** An unparseable value counts as unset (falls back to the config value, then the default).

**Events** n/a

**Example** `{"hideAdult": true}`

**Notes** Internal `Settings.hide_nsfw`: hides games tagged `nsfw` or `adult` (trimmed, ignoring case). The launcher offers it in the defaults only; lapis-discord also reads it per game.

### `hideUnfocused`

**Since** 0.1.0-beta.1

**Params** bool. Default `false`. Per game: yes.

**Result** n/a

**Errors** An unparseable value counts as unset (falls back to the config value, then the default).

**Events** n/a

**Example** `{"hideUnfocused": true}`

**Notes** Internal `Settings.hide_when_unfocused`. Hides only while the game's process is known and not in front (`RunState.focused == Some(false)`). Only processes Lapis started count: a game started through a store client (Steam, Epic, ...) is never seen as focused, so this option cannot hide it reliably. While no game process is known, or focus cannot be read, the presence stays shown. A presence that reads focus waits for the first reading, at most 1 s, before Discord is updated.

### `idleHideMinutes`

**Since** 0.1.0-beta.1

**Params** Whole minutes, 1 to 1440, or `null` (never). No default (absent: never). A larger number is read as 1440. Per game: yes.

**Result** n/a

**Errors** An unparseable value counts as unset (falls back to the config value, then the default).

**Events** n/a

**Example** `{"idleHideMinutes": 15}`

**Notes** Internal `Settings.hide_after_idle_minutes`. A stored 0, negative, fractional (also `5.0`) or non-number value counts as unset; `null` turns it off even when the config sets a value. A presence that reads idle time waits for the first reading, at most 1 s, before Discord is updated.

### `party`

**Since** 0.1.0-beta.1

**Params** bool. Default `true`. Per game: yes.

**Result** n/a

**Errors** An unparseable value counts as unset (falls back to the config value, then the default).

**Events** n/a

**Example** `{"party": false}`

**Notes** Internal `Settings.show_party`.

### `timer`

**Since** 0.1.0-beta.1

**Params** `session` | `none` | `total`. Default `session`. Per game: yes.

**Result** n/a

**Errors** An unparseable value counts as unset (falls back to the config value, then the default).

**Events** n/a

**Example** `{"timer": "total"}`

**Notes** Internal `Settings.timer` (`SessionElapsed`, `None`, `TotalPlaytime`).

### `name`

**Since** 0.1.0-beta.1

**Params** `game` | `lapis`. Default `game`. Per game: yes.

**Result** n/a

**Errors** An unparseable value counts as unset (falls back to the config value, then the default).

**Events** n/a

**Example** `{"name": "lapis"}`

**Notes** Internal `Settings.name` (`GameIfPossible`, `Lapis`).

### `browsing`

**Since** 0.1.0-beta.1

**Params** bool. Default `false`. Per game: defaults only.

**Result** n/a

**Errors** An unparseable value counts as unset (falls back to the config value, then the default).

**Events** n/a

**Example** `{"browsing": true}`

**Notes** Internal `Settings.browsing_library`: the "Browsing library" presence while the launcher window is shown (host param `launcherVisible`), no run is live and `idleHideMinutes` has not fired. Read from the config only; a per-game value is ignored (and core refuses it: not a game setting).
