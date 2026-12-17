# `lapis-discord` Steam `#token` text

How the status text of a Steam game is resolved: the rich-presence key `steam_display` names a
localization token (for example `#Status_Lobby`), and the token's text in the
`getPresenceText` table (`format` `steam-rich-presence`) is what `{status}` shows. The code
is `presence::steam` (`status_text`, `resolve_token`, `substitute_keys`), fed by
`service::mapping::localization_from`. The shared case table
[`fixtures/discord/token-cases.json`](../../../fixtures/discord/token-cases.json) holds every
case below; `tests/token_cases.rs` replays it through that same path. The launcher can vendor
`fixtures/discord/token-cases.json` byte-exact and replay it against its own resolver.

## The five rules

1. **What is a token.** Only the value of the rich-presence key `steam_display` is resolved,
   as a whole value: trimmed, with every leading `#` removed (`#Status_Lobby`, `Status_Lobby`
   and `##Status_Lobby` are the same token). Inside a token's text each `{...}` segment is a
   token name (after `%key%` substitution, rule 4). A `#` anywhere else, or in the value of
   any other key, is literal text. Without `steam_display` the status is the value of the
   plain `status` key, never resolved.
2. **Key matching.** Token names ignore case, a leading `#` is optional and surrounding
   whitespace is trimmed. Rich-presence keys (`steam_display` itself and every `%key%`) match
   exactly first, then ignoring case.
3. **Order.** Each token lookup, at every nesting level, tries the requested language's table
   (`tokens`), then `fallback.tokens`. If anything fails (rule 4), the whole status is
   unresolved and the `unresolved` setting decides: `hide` shows no status, `fallback` shows
   `fallbackText`, `raw` shows the raw `steam_display` value. The result is trimmed and an
   empty one means no status (a resolved empty text does not use `fallbackText`).
   `steamFields` `none` shows no status at all, not even the plain `status` key.
4. **Substitution.** In a token's text `%key%` becomes the rich-presence value, inserted
   literally and never expanded again; `%%` is a literal `%`; a `%` with no closing `%` stays
   literal; a missing key makes the status unresolved. A `{...}` segment first has its
   `%key%` values filled in, then is looked up as a token, recursively, at most 8 tokens deep
   counting the `steam_display` token (`MAX_DEPTH`). A cycle, a missing token (also an empty
   name), a missing key or an unclosed `{` makes the status unresolved; a `}` without a `{`
   is literal. Text between `{...}` segments is substituted piece by piece, so a `%...%`
   pair never spans a segment; `50% of 100%` is a pair naming the key ` of 100`.
5. **Format.** Only the format `steam-rich-presence` (compared exactly, with case) is used. A
   `null` result or any other format gives no table at all, so every `steam_display` is
   unresolved and the `unresolved` setting applies; the plain `status` key still shows.

## The tables of the cases

Language tokens (the fallback table, named `english` in the fixture, holds `#Status_Lobby` as
`English lobby` and `#Only_Fallback` as `From fallback`). Chains `#Depth_1` to `#Depth_8`
(each `{#Depth_n+1}`, the last `end8`) and `#Deep_1` to `#Deep_9` (the last `end9`) are
left out below.

| Token | Text |
| :--- | :--- |
| `#Status_Ranked` | `Ranked: %score% points` |
| `#Status_Main` | `{#Status_%GameMode%} on %map%` |
| `#Status_Lobby` | `In the lobby` |
| `#Plain` | `Plain text` |
| `#Wrap` | `[{ #Status_Lobby }]` |
| `#NoHash` | `{status_lobby}` |
| `#Hash_Text` | `Rank #1 now` |
| `#Percent` | `100%% sure` |
| `#Lone` | `50% done` |
| `#Pair` | `50% of 100%` |
| `#Show_Value` | `Value: %raw%` |
| `#Twice` | `{#Status_Lobby} / {#status_lobby}` |
| `#Loop_A` | `{#Loop_B}` |
| `#Loop_B` | `{#Loop_A}` |
| `#Self` | `{#Self}` |
| `#Missing_Nested` | `{#Nope}` |
| `#Unclosed` | `Start {#Status_Lobby` |
| `#Stray` | `Lobby} open` |
| `#Empty` | `   ` |
| `#Empty_Braces` | `a{}b` |
| `#Mixed` | `{#Only_Fallback} + mix` |

## The cases

Rich presence is the game's key and value pairs; the unresolved column is the `unresolved`
mode (default `steamFields` is `statusOnly`). `none` is no status.

| Case | Rule | Rich presence | Unresolved (other inputs) | Expected |
| :--- | :--- | :--- | :--- | :--- |
| `plain-token` | 1 | `steam_display`: `#Status_Lobby` | hide | `In the lobby` |
| `token-without-hash` | 1 | `steam_display`: `Status_Lobby` | hide | `In the lobby` |
| `several-leading-hashes` | 1 | `steam_display`: `##Status_Lobby` | hide | `In the lobby` |
| `whitespace-around-value` | 1 | `steam_display`: `  #Status_Lobby  ` | hide | `In the lobby` |
| `hash-inside-token-text-is-literal` | 1 | `steam_display`: `#Hash_Text` | hide | `Rank #1 now` |
| `status-key-is-not-a-token` | 1 | `status`: `#Status_Lobby` | hide | `#Status_Lobby` |
| `no-display-uses-status` | 1 | `status`: `Chilling` | hide | `Chilling` |
| `display-wins-over-status` | 1 | `steam_display`: `#Plain`, `status`: `Other` | hide | `Plain text` |
| `no-display-no-status` | 1 | `note`: `x` | fallback (fallbackText `Playing`) | none |
| `empty-display-value` | 1 | `steam_display`: (empty) | fallback (fallbackText `Playing`) | `Playing` |
| `token-name-case` | 2 | `steam_display`: `#STATUS_lobby` | hide | `In the lobby` |
| `nested-name-whitespace` | 2 | `steam_display`: `#Wrap` | hide | `[In the lobby]` |
| `nested-name-without-hash` | 2 | `steam_display`: `#NoHash` | hide | `In the lobby` |
| `display-key-case` | 2 | `STEAM_Display`: `#Status_Lobby` | hide | `In the lobby` |
| `key-case-insensitive` | 2 | `steam_display`: `#Status_Ranked`, `Score`: `7` | hide | `Ranked: 7 points` |
| `key-exact-match-first` | 2 | `steam_display`: `#Status_Ranked`, `score`: `1`, `SCORE`: `2` | hide | `Ranked: 1 points` |
| `language-before-fallback` | 3 | `steam_display`: `#Status_Lobby` | hide | `In the lobby` |
| `fallback-token` | 3 | `steam_display`: `#Only_Fallback` | hide | `From fallback` |
| `nested-token-from-fallback` | 3 | `steam_display`: `#Mixed` | hide | `From fallback + mix` |
| `missing-token-hide` | 3 | `steam_display`: `#Nope` | hide | none |
| `missing-token-fallback` | 3 | `steam_display`: `#Nope` | fallback (fallbackText `Playing`) | `Playing` |
| `missing-token-raw` | 3 | `steam_display`: `  #Nope  ` | raw | `#Nope` |
| `steam-fields-none` | 3 | `steam_display`: `#Status_Lobby` | fallback (steamFields `none`; fallbackText `Playing`) | none |
| `steam-fields-none-with-status` | 3 | `status`: `Chilling` | hide (steamFields `none`) | none |
| `steam-fields-status-only` | 3 | `steam_display`: `#Status_Lobby` | hide (steamFields `statusOnly`) | `In the lobby` |
| `empty-result-is-no-status` | 3 | `steam_display`: `#Empty` | fallback (fallbackText `Playing`) | none |
| `key-substitution` | 4 | `steam_display`: `#Status_Ranked`, `score`: `12` | hide | `Ranked: 12 points` |
| `nested-token-with-key-in-name` | 4 | `steam_display`: `#Status_Main`, `gamemode`: `Ranked`, `map`: `Dust`, `score`: `5` | hide | `Ranked: 5 points on Dust` |
| `key-in-name-missing` | 4 | `steam_display`: `#Status_Main`, `map`: `Dust`, `score`: `5` | hide | none |
| `double-percent` | 4 | `steam_display`: `#Percent` | hide | `100% sure` |
| `lone-percent` | 4 | `steam_display`: `#Lone` | hide | `50% done` |
| `percent-pair-is-a-key` | 4 | `steam_display`: `#Pair` | hide | none |
| `missing-key-hide` | 4 | `steam_display`: `#Status_Ranked` | hide | none |
| `missing-key-fallback` | 4 | `steam_display`: `#Status_Ranked` | fallback (fallbackText `Playing`) | `Playing` |
| `missing-key-raw` | 4 | `steam_display`: `#Status_Ranked` | raw | `#Status_Ranked` |
| `value-inserted-literally` | 4 | `steam_display`: `#Show_Value`, `raw`: `%x% and {#Status_Lobby}` | hide | `Value: %x% and {#Status_Lobby}` |
| `same-token-twice-is-no-cycle` | 4 | `steam_display`: `#Twice` | hide | `In the lobby / In the lobby` |
| `cycle` | 4 | `steam_display`: `#Loop_A` | fallback (fallbackText `Playing`) | `Playing` |
| `self-cycle` | 4 | `steam_display`: `#Self` | hide | none |
| `missing-nested-token` | 4 | `steam_display`: `#Missing_Nested` | hide | none |
| `depth-8-resolves` | 4 | `steam_display`: `#Depth_1` | hide | `end8` |
| `depth-9-unresolved` | 4 | `steam_display`: `#Deep_1` | fallback (fallbackText `Playing`) | `Playing` |
| `unclosed-brace` | 4 | `steam_display`: `#Unclosed` | hide | none |
| `stray-closing-brace` | 4 | `steam_display`: `#Stray` | hide | `Lobby} open` |
| `empty-braces` | 4 | `steam_display`: `#Empty_Braces` | hide | none |
| `other-format-hide` | 5 | `steam_display`: `#Status_Lobby` | hide (format `plain-text`) | none |
| `other-format-fallback` | 5 | `steam_display`: `#Status_Lobby` | fallback (format `plain-text`; fallbackText `Playing`) | `Playing` |
| `other-format-raw` | 5 | `steam_display`: `#Status_Lobby` | raw (format `plain-text`) | `#Status_Lobby` |
| `format-is-case-sensitive` | 5 | `steam_display`: `#Status_Lobby` | hide (format `Steam-Rich-Presence`) | none |
| `other-format-status-still-shown` | 5 | `status`: `Chilling` | hide (format `plain-text`) | `Chilling` |
