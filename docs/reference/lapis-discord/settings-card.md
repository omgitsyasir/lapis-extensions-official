# `lapis-discord` settings: text, card, images and buttons

The rest of the stored settings; the format, layering and the mapping table are in
[settings.md](settings.md). Every key here is in both schemas.

### `memberList`

**Since** 0.1.0 (unreleased)

**Params** `name` | `line1` | `line2` | `appName`. Default `name`. Per game: yes.

**Result** n/a

**Errors** An unparseable value counts as unset (falls back to the config value, then the default).

**Events** n/a

**Example** `{"memberList": "line1"}`

**Notes** Internal `Settings.status_text_source` (`GameTitle`, `Line1`, `Line2`, `AppName`). `appName` (Discord shows the application's name) is lapis-discord only; the launcher does not offer it.

### `line1`

**Since** 0.1.0 (unreleased)

**Params** `{preset, template}`: `preset` is `title` | `status` | `achievements` | `playtime` | `none` | `custom`; `template` (at most 512 characters) is used for `custom` only. Default `{preset: status, template: ""}`. Per game: yes.

**Result** n/a

**Errors** An unparseable value counts as unset (falls back to the config value, then the default).

**Events** n/a

**Example** `{"line1": {"preset": "custom", "template": "{title} · {session}"}}`

**Notes** Internal `Settings.line1`, a template: `title` = `{title}`, `status` = `{status}`, `achievements` = `{achievements}`, `playtime` = `{playtime} played`, `none` = empty, `custom` = its template (absent: empty). Discord's own 128-character cut still applies to the rendered line.

### `line2`

**Since** 0.1.0 (unreleased)

**Params** As `line1`. Default `{preset: none, template: ""}`. Per game: yes.

**Result** n/a

**Errors** An unparseable value counts as unset (falls back to the config value, then the default).

**Events** n/a

**Example** `{"line2": {"preset": "playtime"}}`

**Notes** Internal `Settings.line2`; mapped as `line1`. The achievement flash replaces it for a while at `full`.

### `steamFields`

**Since** 0.1.0 (unreleased)

**Params** `none` | `status` | `keys`. Default `status`. Per game: yes.

**Result** n/a

**Errors** An unparseable value counts as unset (falls back to the config value, then the default).

**Events** n/a

**Example** `{"steamFields": "keys"}`

**Notes** Internal `Settings.steam_fields`: `none` = `SteamFields::None`, `status` = `StatusOnly`, `keys` = `Keys(<steamKeys>)`. `steamFields` and `steamKeys` are each layered on their own, then combined.

### `steamKeys`

**Since** 0.1.0 (unreleased)

**Params** List of strings, each 1 to 64 characters. Default `[]`. Per game: yes.

**Result** n/a

**Errors** An unparseable value counts as unset (falls back to the config value, then the default).

**Events** n/a

**Example** `{"steamKeys": ["score", "map"]}`

**Notes** The keys of `SteamFields::Keys`, used only when `steamFields` is `keys`. Items that are not strings, empty after trimming or over 64 characters are skipped; duplicates are dropped (first kept); at most 64.

### `unresolved`

**Since** 0.1.0 (unreleased)

**Params** `hide` | `fallback` | `raw`. Default `fallback`. Per game: yes.

**Result** n/a

**Errors** An unparseable value counts as unset (falls back to the config value, then the default).

**Events** n/a

**Example** `{"unresolved": "raw"}`

**Notes** Internal `Settings.unresolved_token` (`Hide`, `Fallback`, `Raw`).

### `fallbackText`

**Since** 0.1.0 (unreleased)

**Params** Text, at most 512 characters. Default `In game`. Per game: yes.

**Result** n/a

**Errors** An unparseable value counts as unset (falls back to the config value, then the default).

**Events** n/a

**Example** `{"fallbackText": "Playing"}`

**Notes** Internal `Settings.fallback_text`. The launcher limits it to 64 characters.

### `achievementFlashSeconds`

**Since** 0.1.0 (unreleased)

**Params** Whole seconds, at least 1, or `null` (never). No default (absent: never). Untyped in the schemas. Per game: yes.

**Result** n/a

**Errors** An unparseable value counts as unset (falls back to the config value, then the default).

**Events** n/a

**Example** `{"achievementFlashSeconds": 8}`

**Notes** Internal `Settings.achievement_flash_seconds`. Parsed as `idleHideMinutes`.

### `largeImage`

**Since** 0.1.0 (unreleased)

**Params** `cover` | `hero` | `icon` | `logo`. Default `cover`. Per game: yes.

**Result** n/a

**Errors** An unparseable value counts as unset (falls back to the config value, then the default).

**Events** n/a

**Example** `{"largeImage": "hero"}`

**Notes** Internal `Settings.large_image`.

### `largeImageText`

**Since** 0.1.0 (unreleased)

**Params** Template, at most 512 characters. Default `{title}`. Per game: yes.

**Result** n/a

**Errors** An unparseable value counts as unset (falls back to the config value, then the default).

**Events** n/a

**Example** `{"largeImageText": "Art of {title}"}`

**Notes** Internal `Settings.large_image_text`. lapis-discord only; the launcher does not offer it.

### `smallImage`

**Since** 0.1.0 (unreleased)

**Params** `lapis` | `platform` | `device` | `none`. Default `lapis`. Per game: yes.

**Result** n/a

**Errors** An unparseable value counts as unset (falls back to the config value, then the default).

**Events** n/a

**Example** `{"smallImage": "platform"}`

**Notes** Internal `Settings.small_image` (`LapisLogo`, `PlatformIcon`, `Device`, `None`).

### `smallImageText`

**Since** 0.1.0 (unreleased)

**Params** Template, at most 512 characters. Default `Lapis`. Per game: yes.

**Result** n/a

**Errors** An unparseable value counts as unset (falls back to the config value, then the default).

**Events** n/a

**Example** `{"smallImageText": "via Lapis"}`

**Notes** Internal `Settings.small_image_text`. An explicit `""` stays empty. The launcher's default is `""` and it stores it with the defaults, so a launcher-saved config shows no hover text.

### `clickable`

**Since** 0.1.0 (unreleased)

**Params** `off` | `title` | `line2` | `art`. Default `off`. Per game: yes.

**Result** n/a

**Errors** An unparseable value counts as unset (falls back to the config value, then the default).

**Events** n/a

**Example** `{"clickable": "art"}`

**Notes** Internal `Settings.clickable_title`, `clickable_line2`, `clickable_art`: one of them on, or none for `off`.

### `buttons`

**Since** 0.1.0 (unreleased)

**Params** List of `{kind: none | store | website | pcgamingwiki | custom, label?: 1 to 32 characters, url?: https, at most 512 characters}`. Default `[{kind: store}, {kind: none}]`. Per game: yes.

**Result** n/a

**Errors** An unparseable value counts as unset (falls back to the config value, then the default).

**Events** n/a

**Example** `{"buttons": [{"kind": "website"}, {"kind": "custom", "label": "Mods", "url": "https://mods.example.com"}]}`

**Notes** Internal `Settings.buttons` (`StorePage`, `Website`, `PcGamingWiki`, `Custom {label, url}`). Parsed item by item: `none`, an unknown kind, or a custom button without a non-empty label of at most 32 characters or without an https URL of at most 512 bytes is skipped; the first 2 are kept. The launcher accepts `http://` custom URLs; the schema does not.
