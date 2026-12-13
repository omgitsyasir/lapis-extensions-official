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
| `<app>/expected_description.json` | the `result` that `describe` must give |
| `errors/appdetails_missing.json` | `appdetails` for an app without a store page |
| `errors/achievements_none.json` | `GetGameAchievements` for a game without any |
| `errors/schema.json` | `ISteamUserStats/GetSchemaForGame/v2` (made up, after Valve's docs) |
| `errors/percentages.json` | `ISteamUserStats/GetGlobalAchievementPercentagesForApp/v2` |

`105600` is Terraria, asked in English; `504230` is Celeste, asked in German.
