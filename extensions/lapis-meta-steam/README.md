# lapis-meta-steam

A Lapis `MetadataProvider` for `metadata:steam`, version 0.8.0-beta.4. The host starts it once per
operation, writes one `describe`, `search`, `discover` or `presenceText` request to stdin, and
reads one response line from stdout. Logs go to stderr.

- `describe` describes one game (below).
- `search` finds games by name: up to `limit` (1 to 50) candidates with canonical id, title,
  release year, tags, artwork addresses and a short description.
- `discover` with mode `tags` lists browsing tags in two groups, Themes & Moods (`mood`) and
  Genres (`genre`), each tag with up to four art addresses; with mode `byTag` it gives the
  games of one Steam tag (`tagId` is its decimal id, as in `tags`) like `search` does.
- `presenceText` gives a game's rich presence text table in the asked language, with the
  English one as a fallback (see Presence text).

`search`, `discover` and `presenceText` need no key. Their answers are kept for a while (see Cache).

## What it returns

- `metadata`: description and short description as plain text, developers, publishers,
  genres, categories, platforms, release date, single player, store page, website,
  controller support, Steam and Metacritic ratings, Steam Deck and SteamOS compatibility,
  languages (only when asked in a language that maps to English), ESRB or PEGI age rating.
- `artwork`: poster, hero, header, icon, logo and screenshots. It still carries the logo and
  screenshots for hosts older than the media members below, which they ignore.
- `logo`: the logo, only when it exists.
- `screenshots`: full size and thumbnail addresses only, at most 64.
- `trailers`: name, poster, WebM and MP4 (from the older store shape) and HLS; DASH is not
  sent. At most 16, and only trailers with a stream.
- `dlc`: id, name, short description, release date and header.
- `achievements`: name, description, hidden, rarity and both icons.
- `savePaths`: where the game keeps its Steam Cloud saves, from Steam's UFS rules, as portable
  save path rules (see Save path hints). Only sent when known; the host writes them only for
  an installed game that has none, or on a refresh with `replace`.
- `configPathHints`: config files among those Steam Cloud rules, for this OS, as suggestions
  the host offers the player (see Config path hints). Only sent when there are any.

## Image files

Images are downloaded into the request's `stagingDir`, so the host can keep them for offline
use. Each one is sent with its file (`file`, `thumbFile`) and still with its address
(`remoteUrl`, `thumbUrl`), which is the fallback when there is no file.

- Poster, hero, header, logo and icon come first, then the logo member and trailer posters
  (at most 2 MiB each), then DLC headers (at most 128), then achievement icons (at most
  2000). Screenshots and trailer streams stay addresses only.
- Only HTTPS on Steam's image hosts, without redirects, and only PNG, JPEG, WebP, GIF or ICO
  content.
- At most 8 MiB for artwork, 2 MiB for a DLC header, 1 MiB for an achievement icon, 128 MiB
  and 2048 files in all, and 60 seconds for all downloads together.
- An image that cannot be saved never fails the `describe`.
- Without an absolute `stagingDir` that exists, nothing is downloaded.

A refresh without `replace` only adds what a game lacks: artwork kinds it has none of, and
achievement icons and DLC headers that are absent. A game already described by addresses
alone therefore gets no local files until it is refreshed with `replace: true`.

## Endpoints

| Endpoint | Gives | Key |
| :--- | :--- | :--- |
| `store.steampowered.com/api/appdetails` | the store page | no |
| `IStoreBrowseService/GetItems/v1` | assets (the 616x353 store capsule is the `header` artwork), release, reviews, compatibility, DLC; for `search`, also the tags | no |
| `store.steampowered.com/api/storesearch` | `search`: the apps whose names match | no |
| `store.steampowered.com/tagdata/populartags/<lang>` | tag names for `search` and `discover` | no |
| `IStoreQueryService/Query/v1` | `discover`: games by tag, with art and counts, sorted by Steam's popularity order (`sort` 13; the default order is by app id and shows the oldest games) | no |
| `ISteamUserStats/GetSchemaForGame/v2` | achievements, asked first when there is a key | yes |
| `ISteamUserStats/GetGlobalAchievementPercentagesForApp/v2` | rarity for the schema | no |
| `IPlayerService/GetGameAchievements/v1` | achievements with rarity | no |
| `shared.fastly.steamstatic.com` (`HEAD` of the plain logo, when app info names none) | whether an older app still has a plain logo | no |
| `shared.fastly.steamstatic.com` | the image files (artwork, DLC headers, icons, logos) | no |
| `ICommunityService/GetAppRichPresenceLocalization/v1` | `presenceText`: rich presence text tables (requested language + English) | no (the key is never sent) |
| Steam Connection Manager (PICS app info, anonymous logon) | Steam's own app info for `describe`, read directly like SteamCMD does (no third-party mirror): the `common.library_assets_full.library_logo` file path for the library logo, and Steam Cloud save rules (`ufs`); save rules off with `saveHints: false` (the logo path is read either way) | no |

If the store page or the achievements cannot be fetched for a passing reason, the whole
request fails, since the host cannot tell a partial answer from a whole one. The other
sources only leave out what they would have added.

## Presence text

`presenceText` takes `externalId` (`440` or `steam:440`) and the common params, and makes one
keyless request (with the usual retries) for the Steam language that `language` maps to (an
unknown tag maps to English). Steam answers that language's token list and the English one.

- `tokens`: the first list in the asked language, or `{}` if there is none. `language` in the
  result is the tag as asked.
- `fallback`: `{"language": "en", "tokens"}`, only when the asked language is not English and
  the English list has tokens.
- An app without rich presence gives `tokens` `{}` and no fallback, not an error.
- `fetchedAtMs` (wall clock, milliseconds) and `maxAgeSeconds` (`86400`) come with every
  result.
- Limits, trimmed here so the host never sees more: names of at most 128 bytes, values of at
  most 1024 bytes, names unique ignoring case (the first wins), at most 4096 tokens per table
  (Steam's order), and a response line of at most 1 MiB (the fallback goes first, then the
  tokens). Only counts are logged.
- Nothing is cached here: the host caches per game and language. The Web API key is never read
  or sent for it.

## Save path hints

`describe` reads the game's UFS rules (`ufs.savefiles` and `ufs.rootoverrides`) from Steam's
PICS app info (an anonymous Connection Manager session, read directly like SteamCMD does) and
sends them as `savePaths`, in the tokens the host's save engine (`lapis-saves`, lapis-core
v0.1.0-beta.11) expands:

| UFS root | Path starts with | `os` |
| :--- | :--- | :--- |
| `gameinstall` | `{InstallDir}` | all |
| `WinMyDocuments` | `%DOCUMENTS%` | windows |
| `WinAppDataRoaming` | `%APPDATA%` | windows |
| `WinAppDataLocal` | `%LOCALAPPDATA%` | windows |
| `WinAppDataLocalLow` | `%LOCALLOW%` | windows |
| `WinSavedGames` | `%SAVEDGAMES%` | windows |
| `LinuxHome` | `~` | linux |
| `LinuxXdgDataHome` | `$XDG_DATA_HOME` | linux |
| `LinuxXdgConfigHome` | `$XDG_CONFIG_HOME` | linux |

- `{64BitSteamID}` becomes `{StoreUserId}` and `{Steam3AccountID}` `{StoreAccountId}`, with
  `store: "steam"`, so the host fills in the player's Steam account.
- `platforms` narrows `os` (none means all); `pattern` becomes `include` as it is; `recursive`
  is kept. Save files of one folder (same `os`, depth and store) share one rule, up to 64
  patterns.
- A root override for an OS takes that OS from the save file's own rule and gives a rule of its
  own, below `useinstead` with `addpath` or the first matching `pathtransforms` applied. `!=`
  means every other OS.
- Left out, with one warning line that counts them: the macOS roots (`MacHome`,
  `MacAppSupport`, `MacDocuments`; the engine expands no home folder on macOS yet), any other
  root, patterns with a folder or a token, paths with `..`, a drive, a wildcard or an unknown
  token, overrides with both `addpath` and `pathtransforms` or with an unknown `oscompare`, and
  every rule the host's Rules would refuse or find too wide (for example `%APPDATA%` alone or,
  since lapis-core v0.1.0-beta.8, which judges an anchor by the folder it stands for,
  `%DOCUMENTS%/My Games`, `%SAVEDGAMES%`, `%PUBLIC%/Documents` or `$XDG_CONFIG_HOME` alone).
  The too-wide check is held to lapis-core's `protocol/v1/fixtures/rules/too-wide.json`
  (vendored as `fixtures/core/too-wide.json`, checked by `tests/too_wide.rs`).
  At most 256 rules are sent. `kind`, `workingDir` and `isRegex` are never sent.
- The source is optional: one lookup of at most 15 seconds, with no retry; when it fails
  (Steam cannot be reached, an error, an unreadable answer), the logo path and the save paths
  are left out, with a warning on stderr. An app Steam does not know, or one without UFS rules
  or a library logo, gets none, silently.
- `saveHints: false` in the extension's settings turns the save hints off (see Optional
  settings); the same app info is still read once for the library logo path.

## Config path hints

From the same UFS rules, `describe` also sends `configPathHints` (since 0.6.0-beta.1), per the
sidecar protocol (lapis-core v0.1.0-beta.11): `[{"rule": {"path", "snapshot"}, "reason"}]`, the
rule exactly as `set_config_paths` takes it (lapis-core's `ConfigPathRule`). Hosts before
beta.8 ignore it. The host stores hints as suggestions and never applies them by itself.

- A save file is config-like when its `pattern` (never its folder), in lower case, has a
  literal extension `ini`, `cfg`, `conf`, `config` or `prefs`, or contains `config`, `setting`,
  `option`, `pref` or `keybind`. Steam has no config category; `json`, `xml`, `toml` and `dat`
  are not counted because games keep saves in them too. All-wildcard patterns are not config.
- The path is the save half's folder (same roots, overrides and token mapping) joined with the
  pattern, for example `%LOCALAPPDATA%/Synth/*.cfg`. Only rules for the OS the program runs on
  are sent; the others are expected and not counted.
- `snapshot` is always `false`. The same files stay in `savePaths`, which already back them up;
  the host does not de-duplicate a file that a save rule and a snapshotted config rule both
  name, so `true` would capture it twice. The hint still serves config profiles.
- Left out, with one warning line that counts them: recursive entries (a config rule names one
  folder's files), entries with a Steam id token (config rules refuse `{Store...}`), entries
  that cannot be mapped, and every rule the host would refuse or find too wide: the same list
  as for `savePaths`, with the folder a pattern searches judged (so `%DOCUMENTS%/My Games/x.ini`
  and `$XDG_CONFIG_HOME/x.ini` are too wide). A duplicate path is dropped silently.
  At most 32 hints are sent.
- `reason` is always "Steam Cloud syncs this file and its name looks like a config file".
- The `saveHints` switch covers these hints too: one app info lookup, one cache file while the
  switch is on. When the source fails, both `savePaths` and `configPathHints` are left out.

## Cache

`search` and `discover` keep Steam's answers in `<dataDir>/cache/`, one file named after a
hash of the request (`<16 hex digits>.json`), and in memory for one run. A file is used while
it is younger than: 24 hours for the tag names, 6 hours for the tag lists and the games of a
tag, 30 minutes for a search and its `GetItems` enrichment. A file that is corrupt, for
another address, from the future or unreadable is ignored and replaced; a folder that cannot be
written costs only the cache. Files are written to a temporary name and renamed, and the
folder is pruned to at most 500 files (the oldest go first, down to 400). It is safe to delete.
Failed answers are never kept.

`describe` uses the cache only for the PICS app info behind the save path hints and the
library logo path: one file per app (key `pics://appinfo/<appid>`), kept 7 days and trimmed to
`ufs` and `common.library_assets_full.library_logo`, and only when `dataDir` is an existing
absolute folder and `saveHints` is on.

A cold `discover` of tags makes at most 15 requests (the tag names, one query for each of the
two groups, and a query for each of at most 6 tags per group whose art the group's query did
not fill). Warm, it makes none.

## Optional settings

Two optional settings, declared in the manifest's `configSchema` so a host can show them as a
form: `webApiKey` (below) and `saveHints`, a boolean that is on unless turned off. With
`saveHints` false, `describe` still reads the app info once for the library logo path but
sends neither `savePaths` nor `configPathHints` and keeps no app info cache file.

From lapis-core v0.1.0-beta.7 the host stores them with `set_extension_config`. The key is a
`format: "secret"` field: core keeps it in the OS keychain and passes it at each start in
`LAPIS_EXTENSION_SECRETS` (`{"/webApiKey": "..."}`); `saveHints` comes in the engine's
read-only file named by `LAPIS_EXTENSION_CONFIG` (`<dataDir>/.lapis/extension-config.json`).
The program never reads the keychain and never writes any of these.

Each setting is looked up on its own, first usable value wins:

- `webApiKey`: `LAPIS_EXTENSION_SECRETS["/webApiKey"]`, then the legacy `config.json`, then none.
- `saveHints`: the engine file, then the legacy `config.json`, then `true`. The schema has no
  `default` for it, so a legacy `false` keeps working.

`config.json` in the extension's data folder is still read as that legacy fallback; there is
no migration step in the program, and it never changes the file. A value that is unusable (a
wrong type, a key that is not 32 hex digits, a malformed variable or file) is skipped with a
warning on stderr that never repeats the value. Full rules and host migration notes:
[docs/reference, Config](../../docs/reference/lapis-meta-steam/README.md#config).

## Optional Web API key

No key is needed. With one, achievements are read from Steam's keyed schema first. The Web
API has no keyed equivalent for the store page, artwork, DLC or metadata, so those are
always keyless.

The keyed schema leaves out the descriptions of hidden achievements, so what it leaves blank
is filled in from the keyless endpoint. If the keyed request fails (a refused key, a limit,
an error, an unreadable answer) it is not retried, and the keyless endpoint is used instead.

Set the key in the host's settings for this extension (`webApiKey`). A host that kept it in
`config.json` before should move it with `set_extension_config("lapis-meta-steam",
{"webApiKey": "<key>"})` ([migration notes](../../docs/reference/lapis-meta-steam/README.md#migration-notes-for-hosts));
until then, the legacy file in the extension's data folder
(`<lapis data root>/extension-data/lapis-meta-steam/`) still works:

```json
{ "webApiKey": "your 32 hex digit key" }
```

An empty string or `null` means no key.

## Error codes

| `data.code` | Retryable | When |
| :--- | :--- | :--- |
| `steam.bad-request` | no | the request is not a `describe`, `search`, `discover` or `presenceText` it can serve |
| `steam.unsupported-game` | no | the canonical id or externalId is not a Steam app id |
| `steam.not-found` | no | no source knows the app |
| `steam.rate-limited` | yes | Steam asked to wait |
| `steam.unavailable` | yes | Steam could not be reached |
| `steam.bad-response` | no | Steam's answer was not understood |
| `steam.achievements-unavailable` | no | the game has achievements, and no endpoint gives them |

## Trying it

Offline tests are part of `just verify`. Smoke tests against Steam (need the internet):

```sh
cargo test -p lapis-meta-steam -- --ignored
```

`tests/live_search.rs` holds keyless smoke tests of `search`, `discover` tags and `discover`
by tag (`cargo test -p lapis-meta-steam -- --ignored live_search`).

`tests/live_presence.rs` holds keyless smoke tests of `presenceText`
(`cargo test -p lapis-meta-steam --test live_presence -- --ignored`).

The keyed test takes its key from `STEAM_WEB_API_KEY`, else from
`F:\Projects\.secrets\steam-webapi-key.txt`, and is skipped without one. It puts the key into a
temporary data folder. Only that test reads either.

To run the program by hand, give it one request line. `dataDir` is where the legacy
`config.json` is looked for; to try the host config, set `LAPIS_EXTENSION_SECRETS` (for example
`{"/webApiKey":"<key>"}`) and `LAPIS_EXTENSION_CONFIG` (the path of a JSON file such as
`{"saveHints":false}`) in the environment first. Images are only downloaded if `stagingDir` is an absolute path to an existing,
empty folder. On Windows an absolute path has a drive letter, as below; `/tmp/...` is not one
there, so nothing would be downloaded. On Linux use a path such as `/tmp/steam-staging`.

```sh
mkdir -p C:/steam-staging
echo '{"jsonrpc":"2.0","id":1,"method":"describe","params":{"protocolVersion":1,"capability":"metadata:steam","canonicalId":"steam:105600","title":"Terraria","language":"en","stagingDir":"C:/steam-staging","dataDir":"."}}' | cargo run -q -p lapis-meta-steam
```

## Packaging

`lapis-extension.windows.json` and `lapis-extension.linux.json` are the per-platform manifest
templates (schema v2; no `files`, which `lapis-extpack` adds with each file's hash). Packages
are not signed. Stage, pack and release as described in "Packaging and releases" in the [root README](../../README.md).
