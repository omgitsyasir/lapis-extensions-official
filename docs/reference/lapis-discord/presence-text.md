# `lapis-discord` Steam `#token` text

How the status text of a Steam game is resolved: the rich-presence key `steam_display` names a
localization token (for example `#Status_Lobby`), and the token's text in the
`getPresenceText` table (`format` `steam-rich-presence`) is what `{status}` shows. The code
is `presence::steam` (`status_text`, `resolve_token`, `substitute_keys`), fed by
`service::mapping::localization_from`. The shared case table
[`fixtures/discord/token-cases.json`](../../../fixtures/discord/token-cases.json) holds every
case below; `tests/token_cases.rs` replays it through that same path. The launcher can vendor
`fixtures/discord/token-cases.json` byte-exact and replay it against its own resolver.

## Changed in 0.1.0-beta.2

- A `%...%` span is a key reference only when it holds a valid key (`A-Z a-z 0-9 _`); any
  other `%` is literal (before, `50% of 100%` named the key ` of 100` and was unresolved).
- A token whose text is empty after trimming is unresolved, so `unresolved` applies (before,
  it was no status regardless of the setting).
- The fixture `fixtures/discord/token-cases.json` carries `"version": 2` (version 1 is the
  one of 0.1.0-beta.1); cases were renamed or changed accordingly.

## Changed in 0.1.0-beta.4

No behaviour changes. The fixture carries `"version": 3`: five new cases (duplicate table
names, `# x`, `Status` and `STATUS`, an empty language entry, an empty nested token) and the
table entries they need. The values of `steamFields`, `format` and `fallbackText` in the case
table are now quoted.

## The five rules

1. **What is a token.** Only the value of the rich-presence key `steam_display` is resolved,
   as a whole value: trimmed, with every leading `#` removed (`#Status_Lobby`, `Status_Lobby`
   and `##Status_Lobby` are the same token). Inside a token's text each `{...}` segment is a
   token name (after `%key%` substitution, rule 4). A `#` anywhere else, or in the value of
   any other key, is literal text. Without `steam_display` the status is the value of the
   plain `status` key, never resolved.
2. **Key matching.** Token names ignore case, a leading `#` is optional and surrounding
   whitespace is trimmed. Rich-presence keys (`steam_display` itself and every `%key%`) match
   exactly first, then ignoring ASCII case only; token names use full Unicode lowercasing.
   Among keys that differ only in case with no exact match, the first in sorted order wins.
   The lookup trims once more after the `#` is removed, so `# x` finds the entry `#x`. A table
   key `# x` keeps its space and is reached only when no key normalises to `x`. Entries of the table that normalise to the same token name collapse: the last one
   in the byte order of the original keys (as UTF-8) wins.
3. **Order.** Each token lookup, at every nesting level, tries the requested language's table
   (`tokens`), then `fallback.tokens`. An empty or blank entry is found, so `fallback.tokens`
   is not tried; as a nested token it adds its text and resolution goes on. If anything fails (rule 4), the whole status is
   unresolved and the `unresolved` setting decides: `hide` shows no status, `fallback` shows
   `fallbackText`, `raw` shows the raw `steam_display` value. A token whose text is empty after
   trimming counts as unresolved too, so the same setting applies (`hide` no status,
   `fallback` the `fallbackText`, `raw` the raw value). The shown result is trimmed and an
   empty one means no status (the plain `status` key, `fallbackText` or raw value included).
   `steamFields` `none` shows no status at all, not even the plain `status` key.
4. **Substitution.** In a token's text `%key%` becomes the rich-presence value, inserted
   literally and never expanded again (this includes the `steam_display` value itself: it is
   one token name and is never `%key%`-substituted or `{...}`-expanded). A `%...%` span is a
   key reference only when what lies between the two `%` is a valid key, one or more of
   `A-Z a-z 0-9 _`; `%%` is a literal `%`. Any other `%` stays literal and scanning goes on
   right after it, so a closing `%` may open the next span: `50% of 100%` is unchanged and
   `%a b%c%` is `%a b` followed by the value of `c`. A missing valid key makes the status
   unresolved. A `{...}` segment first has its
   `%key%` values filled in, then is looked up as a token, recursively, at most 8 tokens deep
   counting the `steam_display` token (`MAX_DEPTH`). A cycle, a missing token (also an empty
   name), a missing key or an unclosed `{` makes the status unresolved; a `}` without a `{`
   is literal. Text between `{...}` segments is substituted piece by piece, so a `%...%`
   span never spans a segment. The span rule also applies to a `{...}` token name.
5. **Format.** `template` is not a format lapis-discord reads: the only one used is
   `steam-rich-presence` (compared exactly, with case). A `null` result or any other format,
   `template` included, gives no table at all, so every `steam_display` is
   unresolved and the `unresolved` setting applies; the plain `status` key still shows.

## The tables of the cases

Language tokens (the fallback table, named `english` in the fixture, holds `#Status_Lobby` as
`English lobby`, `#Only_Fallback` as `From fallback` and `#Blank_Here` as `English text`). Chains `#Depth_1` to `#Depth_8`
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
| `#Split` | `%a b%c%` |
| `#Half` | `50% of %score%` |
| `#100% Lobby` | `Full lobby` |
| `#Brace_Span` | `{#100% Lobby} now` |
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
| `#Dup` | `hash mixed` |
| `#dup` | `hash lower` |
| `DUP` | `bare upper` |
| `#x` | `tight` |
| `# x` | `spaced` |
| `#Blank_Here` | (empty) |
| `#Around_Blank` | `A{#Blank_Here}B` |

## The cases

The fixture is authoritative: `tests/token_cases.rs` fails when a row here differs from its
fixture case in any column. Rich presence is the game's key and value pairs; values are shown
as JSON strings so leading and trailing spaces are visible. The unresolved column is the
`unresolved` mode (default `steamFields` is `statusOnly`) with any other inputs in
parentheses. `none` is no status.

| Case | Rule | Rich presence | Unresolved (other inputs) | Expected |
| :--- | :--- | :--- | :--- | :--- |
| `plain-token` | 1 | `steam_display`: `"#Status_Lobby"` | hide | `"In the lobby"` |
| `token-without-hash` | 1 | `steam_display`: `"Status_Lobby"` | hide | `"In the lobby"` |
| `several-leading-hashes` | 1 | `steam_display`: `"##Status_Lobby"` | hide | `"In the lobby"` |
| `whitespace-around-value` | 1 | `steam_display`: `"  #Status_Lobby  "` | hide | `"In the lobby"` |
| `hash-inside-token-text-is-literal` | 1 | `steam_display`: `"#Hash_Text"` | hide | `"Rank #1 now"` |
| `status-key-is-not-a-token` | 1 | `status`: `"#Status_Lobby"` | hide | `"#Status_Lobby"` |
| `no-display-uses-status` | 1 | `status`: `"Chilling"` | hide | `"Chilling"` |
| `display-wins-over-status` | 1 | `status`: `"Other"`, `steam_display`: `"#Plain"` | hide | `"Plain text"` |
| `no-display-no-status` | 1 | `note`: `"x"` | fallback (fallbackText `"Playing"`) | none |
| `empty-display-value` | 1 | `steam_display`: `""` | fallback (fallbackText `"Playing"`) | `"Playing"` |
| `token-name-case` | 2 | `steam_display`: `"#STATUS_lobby"` | hide | `"In the lobby"` |
| `nested-name-whitespace` | 2 | `steam_display`: `"#Wrap"` | hide | `"[In the lobby]"` |
| `nested-name-without-hash` | 2 | `steam_display`: `"#NoHash"` | hide | `"In the lobby"` |
| `display-key-case` | 2 | `STEAM_Display`: `"#Status_Lobby"` | hide | `"In the lobby"` |
| `key-case-insensitive` | 2 | `Score`: `"7"`, `steam_display`: `"#Status_Ranked"` | hide | `"Ranked: 7 points"` |
| `key-exact-match-first` | 2 | `SCORE`: `"2"`, `score`: `"1"`, `steam_display`: `"#Status_Ranked"` | hide | `"Ranked: 1 points"` |
| `duplicate-table-names-last-in-byte-order-wins` | 2 | `steam_display`: `"#dup"` | hide | `"bare upper"` |
| `space-after-hash-is-trimmed-at-lookup` | 2 | `steam_display`: `"# x"` | hide | `"tight"` |
| `status-keys-first-in-byte-order` | 2 | `STATUS`: `"upper"`, `Status`: `"mixed"` | hide | `"upper"` |
| `language-before-fallback` | 3 | `steam_display`: `"#Status_Lobby"` | hide | `"In the lobby"` |
| `fallback-token` | 3 | `steam_display`: `"#Only_Fallback"` | hide | `"From fallback"` |
| `nested-token-from-fallback` | 3 | `steam_display`: `"#Mixed"` | hide | `"From fallback + mix"` |
| `missing-token-hide` | 3 | `steam_display`: `"#Nope"` | hide | none |
| `missing-token-fallback` | 3 | `steam_display`: `"#Nope"` | fallback (fallbackText `"Playing"`) | `"Playing"` |
| `missing-token-raw` | 3 | `steam_display`: `"  #Nope  "` | raw | `"#Nope"` |
| `steam-fields-none` | 3 | `steam_display`: `"#Status_Lobby"` | fallback (steamFields `"none"`; fallbackText `"Playing"`) | none |
| `steam-fields-none-with-status` | 3 | `status`: `"Chilling"` | hide (steamFields `"none"`) | none |
| `steam-fields-status-only` | 3 | `steam_display`: `"#Status_Lobby"` | hide (steamFields `"statusOnly"`) | `"In the lobby"` |
| `empty-result-is-unresolved-fallback` | 3 | `steam_display`: `"#Empty"` | fallback (fallbackText `"Playing"`) | `"Playing"` |
| `empty-result-is-unresolved-hide` | 3 | `steam_display`: `"#Empty"` | hide | none |
| `empty-result-is-unresolved-raw` | 3 | `steam_display`: `"#Empty"` | raw | `"#Empty"` |
| `empty-language-entry-skips-fallback` | 3 | `steam_display`: `"#Blank_Here"` | fallback (fallbackText `"Playing"`) | `"Playing"` |
| `empty-nested-token-adds-nothing` | 3 | `steam_display`: `"#Around_Blank"` | hide | `"AB"` |
| `key-substitution` | 4 | `score`: `"12"`, `steam_display`: `"#Status_Ranked"` | hide | `"Ranked: 12 points"` |
| `nested-token-with-key-in-name` | 4 | `gamemode`: `"Ranked"`, `map`: `"Dust"`, `score`: `"5"`, `steam_display`: `"#Status_Main"` | hide | `"Ranked: 5 points on Dust"` |
| `key-in-name-missing` | 4 | `map`: `"Dust"`, `score`: `"5"`, `steam_display`: `"#Status_Main"` | hide | none |
| `double-percent` | 4 | `steam_display`: `"#Percent"` | hide | `"100% sure"` |
| `lone-percent` | 4 | `steam_display`: `"#Lone"` | hide | `"50% done"` |
| `percent-span-not-a-key-is-literal` | 4 | `steam_display`: `"#Pair"` | hide | `"50% of 100%"` |
| `closing-percent-opens-next-span` | 4 | `c`: `"C"`, `steam_display`: `"#Split"` | hide | `"%a bC"` |
| `closing-percent-opens-missing-key` | 4 | `steam_display`: `"#Split"` | hide | none |
| `literal-span-then-key-span` | 4 | `score`: `"5"`, `steam_display`: `"#Half"` | hide | `"50% of 5"` |
| `literal-span-in-braces` | 4 | `steam_display`: `"#Brace_Span"` | hide | `"Full lobby now"` |
| `missing-key-hide` | 4 | `steam_display`: `"#Status_Ranked"` | hide | none |
| `missing-key-fallback` | 4 | `steam_display`: `"#Status_Ranked"` | fallback (fallbackText `"Playing"`) | `"Playing"` |
| `missing-key-raw` | 4 | `steam_display`: `"#Status_Ranked"` | raw | `"#Status_Ranked"` |
| `value-inserted-literally` | 4 | `raw`: `"%x% and {#Status_Lobby}"`, `steam_display`: `"#Show_Value"` | hide | `"Value: %x% and {#Status_Lobby}"` |
| `same-token-twice-is-no-cycle` | 4 | `steam_display`: `"#Twice"` | hide | `"In the lobby / In the lobby"` |
| `cycle` | 4 | `steam_display`: `"#Loop_A"` | fallback (fallbackText `"Playing"`) | `"Playing"` |
| `self-cycle` | 4 | `steam_display`: `"#Self"` | hide | none |
| `missing-nested-token` | 4 | `steam_display`: `"#Missing_Nested"` | hide | none |
| `depth-8-resolves` | 4 | `steam_display`: `"#Depth_1"` | hide | `"end8"` |
| `depth-9-unresolved` | 4 | `steam_display`: `"#Deep_1"` | fallback (fallbackText `"Playing"`) | `"Playing"` |
| `unclosed-brace` | 4 | `steam_display`: `"#Unclosed"` | hide | none |
| `stray-closing-brace` | 4 | `steam_display`: `"#Stray"` | hide | `"Lobby} open"` |
| `empty-braces` | 4 | `steam_display`: `"#Empty_Braces"` | hide | none |
| `other-format-hide` | 5 | `steam_display`: `"#Status_Lobby"` | hide (format `"plain-text"`) | none |
| `other-format-fallback` | 5 | `steam_display`: `"#Status_Lobby"` | fallback (format `"plain-text"`; fallbackText `"Playing"`) | `"Playing"` |
| `other-format-raw` | 5 | `steam_display`: `"#Status_Lobby"` | raw (format `"plain-text"`) | `"#Status_Lobby"` |
| `format-is-case-sensitive` | 5 | `steam_display`: `"#Status_Lobby"` | hide (format `"Steam-Rich-Presence"`) | none |
| `other-format-status-still-shown` | 5 | `status`: `"Chilling"` | hide (format `"plain-text"`) | `"Chilling"` |
