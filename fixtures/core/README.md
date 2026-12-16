# lapis-core fixtures

Copies of lapis-core's published protocol fixtures, kept here so that tests run offline and
never read a lapis-core checkout or the network.

| File | lapis-core tag | Path there | Git blob | Read by |
| :--- | :--- | :--- | :--- | :--- |
| `too-wide.json` | `v0.1.0-beta.9` | `protocol/v1/fixtures/rules/too-wide.json` | `a8d9b51f49f50b215d2fc68a195a9c1f9ffd94b4` | `extensions/lapis-meta-steam/tests/too_wide.rs` |

`too-wide.json` is core's canonical list of save and config folders too wide for one game
(`rules.tooWide`), with the anchors and judged cases; its meaning is in lapis-core's
`protocol/v1/fixtures/README.md` ("Too-wide rules").

The files are copied byte-for-byte (`git hash-object` must print the blob above) and never
edited here. At every lapis-core bump they are copied again from the new tag, together with
this note.
