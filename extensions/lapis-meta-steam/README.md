# lapis-meta-steam

A Lapis `MetadataProvider` for `metadata:steam`. The host starts it once per game, writes one
`describe` request to stdin, and reads one response line from stdout. Logs go to stderr.

## What it returns

- `metadata`: description and short description as plain text, developers, publishers,
  genres, categories, platforms, release date, single player, store page, website,
  controller support, Steam and Metacritic ratings, Steam Deck and SteamOS compatibility,
  languages (only when asked in a language that maps to English), ESRB or PEGI age rating.
- `artwork`: poster, hero, header, icon, logo and screenshots, as addresses only.
- `dlc`: id, name, short description, release date and header.
- `achievements`: name, description, hidden, rarity and both icons.

Nothing is downloaded into `stagingDir`, so the library holds no art for offline use yet.

## Endpoints

| Endpoint | Gives | Key |
| :--- | :--- | :--- |
| `store.steampowered.com/api/appdetails` | the store page | no |
| `IStoreBrowseService/GetItems/v1` | assets, release, reviews, compatibility, DLC | no |
| `IPlayerService/GetGameAchievements/v1` | achievements with rarity | no |
| `shared.akamai.steamstatic.com` (`HEAD`) | whether there is a logo | no |
| `ISteamUserStats/GetSchemaForGame/v2` | achievements, as a fallback | yes |
| `ISteamUserStats/GetGlobalAchievementPercentagesForApp/v2` | rarity for the fallback | no |

If the store page or the achievements cannot be fetched for a passing reason, the whole
request fails, since the host cannot tell a partial answer from a whole one. The other
sources only leave out what they would have added.

## Optional Web API key

No key is needed. It is used only if the keyless achievements call fails for good. Put it in
`config.json` in the extension's data folder
(`<lapis data root>/extension-data/lapis-meta-steam/`):

```json
{ "webApiKey": "your 32 hex digit key" }
```

The program does not read a key from the environment, which the host clears. The fallback
has not been tried against the real API.

## Error codes

| `data.code` | Retryable | When |
| :--- | :--- | :--- |
| `steam.bad-request` | no | the request is not a `describe` it can serve |
| `steam.unsupported-game` | no | the canonical id is not `steam:<app id>` |
| `steam.not-found` | no | no source knows the app |
| `steam.rate-limited` | yes | Steam asked to wait |
| `steam.unavailable` | yes | Steam could not be reached |
| `steam.bad-response` | no | Steam's answer was not understood |
| `steam.achievements-unavailable` | no | the game has achievements that only a key can read |

## Trying it

Offline tests are part of `just verify`. A smoke test against Steam (needs the internet):

```sh
cargo test -p lapis-meta-steam -- --ignored
```

It puts the key in `LAPIS_STEAM_WEB_API_KEY`, if set, into a temporary data folder. Only that
test reads the variable.

To run the program by hand, give it one request line with an existing data folder:

```sh
echo '{"jsonrpc":"2.0","id":1,"method":"describe","params":{"protocolVersion":1,"capability":"metadata:steam","canonicalId":"steam:105600","title":"Terraria","language":"en","stagingDir":".","dataDir":"."}}' | cargo run -q -p lapis-meta-steam
```

## Not done yet

Packaging and signing: `lapis-extension.json` here is a template without `files`,
`entryPoints`, `publisherKey` or `signature`, so it cannot be installed as it is.
