# Steam fixtures

Answers for the `lapis-meta-steam` tests, so they run offline. They are trimmed (a few
achievements, DLC and screenshots) from local Steam dumps and reshaped to what each endpoint
answers. Some texts and values are made up for the tests (German texts, age ratings, two DLC
descriptions, the second Terraria DLC's name). They hold no key and no account data.

`schema.json` and `percentages.json` are trimmed shapes of the live keyed answers, for the
achievements in `achievements.json`, in the same order. As live, hidden achievements have no
description there. The percentages are a tenth off those in `achievements.json`, so a test
can tell which one was used.

| File | Stands for |
| :--- | :--- |
| `<app>/appdetails.json` | `store.steampowered.com/api/appdetails` |
| `<app>/getitems.json` | `IStoreBrowseService/GetItems/v1` for the game |
| `<app>/getitems_dlc.json` | `IStoreBrowseService/GetItems/v1` for its DLC |
| `<app>/achievements.json` | `IPlayerService/GetGameAchievements/v1` |
| `<app>/schema.json` | `ISteamUserStats/GetSchemaForGame/v2` |
| `<app>/percentages.json` | `ISteamUserStats/GetGlobalAchievementPercentagesForApp/v2` |
| `<app>/steamcmd.json` | Steam's PICS app info of `<app>`, trimmed from the local dumps (`01_pics_full.json`) to `appid`, the change number, `common` name and type, a `depots` stub (Celeste, so a test can see the cache drop it) and `ufs`; Terraria has no save files there. Kept in the old public mirror's JSON shape (`{"status": "success", "data": {"<app>": {...}}}`) because the fake PICS source in `tests/support` reads it; the real source reads PICS from Steam's Connection Manager directly |
| `<app>/expected_description.json` | the `result` that `describe` must give |
| `errors/appdetails_missing.json` | `appdetails` for an app without a store page |
| `errors/achievements_none.json` | `GetGameAchievements` for a game without any |
| `errors/schema.json` | `ISteamUserStats/GetSchemaForGame/v2` (made up, after Valve's docs) |
| `errors/percentages.json` | `ISteamUserStats/GetGlobalAchievementPercentagesForApp/v2` |

`105600` is Terraria, asked in English; `504230` is Celeste, asked in German.

## `steamcmd/`

| File | Stands for |
| :--- | :--- |
| `steamcmd/synthetic_ufs.json` | PICS app info of 105600, made up: `ufs` rules covering every root kind, overrides (`addpath`, `pathtransforms`, macOS, one that is too complex), both Steam id tokens, merging, duplicates and each reason a location is left out |
| `steamcmd/expected_save_paths.json` | the exact `savePaths` it must give |
| `steamcmd/synthetic_config_ufs.json` | PICS app info of 105600, made up: `ufs` rules with config-like and other file names, for `configPathHints`: an override, a duplicate, both Steam id tokens, a recursive entry, too-wide folders (an empty path below `%APPDATA%`, `%DOCUMENTS%/My Games`), Linux- and macOS-only entries |
| `steamcmd/expected_config_hints_windows.json` | the exact `configPathHints` it must give on Windows |
| `steamcmd/expected_config_hints_linux.json` | the same on Linux |

## `search/`

Answers for `search` and `discover`, captured on 2026-12-13 from the live keyless endpoints
and trimmed: only the members the program reads are kept, and each game keeps at most 10 to
12 of its tags. They hold no key and no account data. The `expected_*` files are the exact
`result` objects the offline tests get from the fixtures, kept for the launcher's mock.

| File | Stands for |
| :--- | :--- |
| `search/storesearch_celeste.json` | `store.steampowered.com/api/storesearch/?term=celeste` (9 apps; price, platforms and scores dropped; Steam returned no non-app item for it, the tests add some) |
| `search/storesearch_terraria.json` | the same for `term=terraria` (3 apps) |
| `search/getitems_celeste.json` | `IStoreBrowseService/GetItems/v1` with tags, for the 9 apps of the Celeste search |
| `search/getitems_terraria.json` | the same for the 3 apps of the Terraria search |
| `search/populartags.json` | `tagdata/populartags/english`, trimmed to 80 tags, with every tag that is curated |
| `search/query_themes_moods.json` | `IStoreQueryService/Query/v1` for the 14 Themes & Moods tags (any of them), top 100 by `sort` 13 trimmed to the 22 games that cover most tags 4 times; Retro and Wholesome are in none of the top 100 |
| `search/query_genres.json` | the same for the 14 Genres tags (22 games) |
| `search/query_tag_<id>.json` | the query for one tag, 8 games, for the tags the group queries leave short of art: 4004 Retro, 5716 Mystery, 97376 Cozy, 552282 Wholesome, 1664 Puzzle, 1625 Platformer, 1716 Roguelike |
| `search/query_bytag_1625.json` | the platformers, 12 games: the top 11 of the live top 50 (`sort` 13) and Celeste, which was 21st, so that a known game is in it |
| `search/expected_search_celeste.json` | the `result` of `search` for "celeste", limit 10 |
| `search/expected_search_terraria.json` | the same for "terraria" |
| `search/expected_discover_tags.json` | the `result` of `discover` mode `tags` |
| `search/expected_discover_bytag_1625.json` | the `result` of `discover` mode `byTag`, tag 1625, limit 12 |

One `tagids_must_match` entry with several tag ids matches games with any of them (checked
live: the count for `[1654, 1625]` was 41835, about the sum of 25261 and 17864 less their
overlap).

## `movies` in `appdetails`

`105600` has Steam's new shape (`hls_h264` and `dash_*` strings; the first two entries are
verbatim from `fixtures/mock_dumps/105600_Terraria/07_store_appdetails.json`, the source), and
`504230` the old shape (`webm` and `mp4` objects of `480` and `max`; the first entry follows
the dumps' Celeste trailer). Made up for the tests: Terraria's third entry (DASH only, so it is
dropped), and Celeste's second (no name, no poster, only a `480` WebM, kept) and third (an
empty `webm`, dropped).

## `presence/`

Answers for `presenceText`. Recorded on 2026-12-16 with a plain keyless HTTPS GET of
`api.steampowered.com/ICommunityService/GetAppRichPresenceLocalization/v1/?appid=<id>&language=<name>`
(no key, no cookies, a generic User-Agent), stored byte for byte as Steam sent them;
`malformed.json` is made up. They hold no key and no account data. Over-limit, duplicate,
non-string and 1 MiB cases are built in code (`tests/support/presence.rs`), not kept as files.

| File | Stands for |
| :--- | :--- |
| `presence/440_german.json` | `?appid=440&language=german` (Team Fortress 2): the German list, then the English one, 15 tokens each |
| `presence/440_english.json` | `?appid=440&language=english`: the English list only |
| `presence/10_none.json` | `?appid=10&language=german` (Counter-Strike, no rich presence): `{"response":{"appid":10}}`, no `token_lists` |
| `presence/malformed.json` | made up: `token_lists` is a string, which must be `steam.bad-response` |
