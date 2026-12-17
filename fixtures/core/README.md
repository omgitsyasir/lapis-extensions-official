# lapis-core fixtures

Copies of lapis-core's published protocol fixtures, kept here so that tests run offline and
never read a lapis-core checkout or the network.

| File | lapis-core tag | Path there | Git blob | Read by |
| :--- | :--- | :--- | :--- | :--- |
| `too-wide.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/rules/too-wide.json` | `a8d9b51f49f50b215d2fc68a195a9c1f9ffd94b4` | `extensions/lapis-meta-steam/tests/too_wide.rs` |
| `sidecar/initialize/ok.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/initialize/ok.json` | `f872b43daedfcf28ffe34d02eed8f95f57ef4b4c` | `extensions/lapis-remote-store/tests/conformance_setup.rs`, `extensions/lapis-p2p-sync/tests/conformance.rs` |
| `sidecar/initialize/host-params.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/initialize/host-params.json` | `a9c5e298b6e61518b53a9963e682e3ffdf163365` | `extensions/lapis-remote-store/tests/conformance_setup.rs`, `extensions/lapis-p2p-sync/tests/conformance.rs` |
| `sidecar/initialize/protocol-mismatch.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/initialize/protocol-mismatch.json` | `3a5d1e6ab66e8b56a314588e49f52cfe0bf77927` | `extensions/lapis-remote-store/tests/conformance_setup.rs`, `extensions/lapis-p2p-sync/tests/conformance.rs` |
| `sidecar/configure/ok.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/configure/ok.json` | `ff58eef28de1b7b73d9f5f34d1cfc9f440e8ccfd` | `extensions/lapis-remote-store/tests/conformance_setup.rs`, `extensions/lapis-p2p-sync/tests/conformance.rs` |
| `sidecar/configure/host-params.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/configure/host-params.json` | `75a9abe41337cc6ced6707d60d2f8d15a6ae8d76` | `extensions/lapis-remote-store/tests/conformance_setup.rs`, `extensions/lapis-p2p-sync/tests/conformance.rs` |
| `sidecar/configure/invalid-config.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/configure/invalid-config.json` | `9a0d00c5f18d809d1cc01b7fbe7529090f9df28f` | `extensions/lapis-remote-store/tests/conformance_setup.rs`, `extensions/lapis-p2p-sync/tests/conformance.rs` |
| `sidecar/forget/ok.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/forget/ok.json` | `86221a7795752997ab36b160b01f3df478abdfa4` | `extensions/lapis-remote-store/tests/conformance_setup.rs`, `extensions/lapis-p2p-sync/tests/conformance.rs` |
| `sidecar/authorize/ok.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/authorize/ok.json` | `3fa9f1bc43da9170d18997382e1e217740e151b2` | `extensions/lapis-remote-store/tests/conformance_setup.rs`, `extensions/lapis-p2p-sync/tests/conformance.rs` |
| `sidecar/authorize/denied.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/authorize/denied.json` | `80bb62093e4835571ae89ac3d1ba036efa40a07e` | `extensions/lapis-remote-store/tests/conformance_setup.rs`, `extensions/lapis-p2p-sync/tests/conformance.rs` |
| `sidecar/test/ok.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/test/ok.json` | `14832de5ab9614944f09b4c703815188ce43356d` | `extensions/lapis-remote-store/tests/conformance_setup.rs`, `extensions/lapis-p2p-sync/tests/conformance.rs` |
| `sidecar/unlock/ok.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/unlock/ok.json` | `03692ee0d76ecaf11fe805d4a97afdb3460a40f7` | `extensions/lapis-remote-store/tests/conformance_setup.rs`, `extensions/lapis-p2p-sync/tests/conformance.rs` |
| `sidecar/unlock/not-initialized.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/unlock/not-initialized.json` | `6d61e815b0574ff81d2d768ee4a309568c23b921` | `extensions/lapis-remote-store/tests/conformance_setup.rs`, `extensions/lapis-p2p-sync/tests/conformance.rs` |
| `sidecar/lock/ok.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/lock/ok.json` | `78454b5b70a1735ec54debd3af963adec220896a` | `extensions/lapis-remote-store/tests/conformance_setup.rs`, `extensions/lapis-p2p-sync/tests/conformance.rs` |
| `sidecar/status/ok.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/status/ok.json` | `1ccd53c8b2db99822321001205cc2671f265d4ee` | `extensions/lapis-remote-store/tests/conformance_setup.rs`, `extensions/lapis-p2p-sync/tests/conformance.rs` |
| `sidecar/status/auth-required.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/status/auth-required.json` | `51bfd6780f6d10e7c778444dd4373558b2dfb3fa` | `extensions/lapis-remote-store/tests/conformance_setup.rs`, `extensions/lapis-p2p-sync/tests/conformance.rs` |
| `sidecar/pushOps/ok.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/pushOps/ok.json` | `a9fa57db68417cf21094e741661ba9a7bf820120` | `extensions/lapis-remote-store/tests/conformance_sync.rs`, `extensions/lapis-p2p-sync/tests/conformance_sync.rs` |
| `sidecar/pullOps/pages.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/pullOps/pages.json` | `41a1888a1cd8ca3b1c6a01956390b0ffe6f3126d` | `extensions/lapis-remote-store/tests/conformance_sync.rs`, `extensions/lapis-p2p-sync/tests/conformance_sync.rs` |
| `sidecar/pullOps/cursor-expired.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/pullOps/cursor-expired.json` | `5ef9d326e6bcdd59623ac67fd0572fda18487ba8` | `extensions/lapis-remote-store/tests/conformance_sync.rs`, `extensions/lapis-p2p-sync/tests/conformance_sync.rs` |
| `sidecar/hasBlobs/ok.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/hasBlobs/ok.json` | `4a4db405302c1e54cad380e1e3a4996cdefe9413` | `extensions/lapis-remote-store/tests/conformance_sync.rs`, `extensions/lapis-p2p-sync/tests/conformance_sync.rs` |
| `sidecar/putBlob/ok.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/putBlob/ok.json` | `302a7170d913dbafeac088bf9563c87bcc37c503` | `extensions/lapis-remote-store/tests/conformance_sync.rs`, `extensions/lapis-p2p-sync/tests/conformance_sync.rs` |
| `sidecar/getBlob/ok.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/getBlob/ok.json` | `0cc752dd9898a6ddebffbd5dd381819de4e64154` | `extensions/lapis-remote-store/tests/conformance_sync.rs`, `extensions/lapis-p2p-sync/tests/conformance_sync.rs` |
| `sidecar/getBlob/not-found.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/getBlob/not-found.json` | `bfb1f9ac7d0928c3499af6554f04b9f00faeb176` | `extensions/lapis-remote-store/tests/conformance_sync.rs`, `extensions/lapis-p2p-sync/tests/conformance_sync.rs` |
| `sidecar/remote-cancel/cancel.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/remote-cancel/cancel.json` | `cef0b303bdd7b1bc7961466e9e87b274e63dbe95` | `extensions/lapis-remote-store/tests/conformance_sync.rs`, `extensions/lapis-p2p-sync/tests/conformance_sync.rs` |
| `sidecar/remote-notifications/notifications.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/remote-notifications/notifications.json` | `2f6c07486044cd5097a552ace5f1436879507a82` | `extensions/lapis-remote-store/tests/conformance_sync.rs`, `extensions/lapis-p2p-sync/tests/conformance_sync.rs` |
| `sidecar/shutdown/ok.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/shutdown/ok.json` | `2241bc57a48c57edef5384ee2a1f1e3be999eb00` | `extensions/lapis-remote-store/tests/conformance_setup.rs`, `extensions/lapis-p2p-sync/tests/conformance.rs` |
| `sidecar/pullOps/settings-ops.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/pullOps/settings-ops.json` | `4cb90064fb349cee8dc9b29ff271b3a632dbc3b4` | `extensions/lapis-remote-store/tests/conformance_sync.rs`, `extensions/lapis-p2p-sync/tests/conformance_sync.rs` |
| `sidecar/initialize/service.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/initialize/service.json` | `4cad338420630a0426045835e6856ab5bef039c8` | `extensions/lapis-discord/tests/core_fixtures_initialize.rs` |
| `sidecar/initialize/service-language.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/initialize/service-language.json` | `8334055a165525ff603608d8eb1bcdcdd4d8921b` | `extensions/lapis-discord/tests/core_fixtures_initialize.rs` |
| `sidecar/service-events/achievement-unlocked.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/service-events/achievement-unlocked.json` | `668b6a6651013eebac968e8b323389172c5b2df2` | `extensions/lapis-discord/tests/core_fixtures_events.rs` |
| `sidecar/service-events/events-dropped.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/service-events/events-dropped.json` | `c31760a869421a3ae16a650d587eac94a4e123c0` | `extensions/lapis-discord/tests/core_fixtures_events.rs` |
| `sidecar/service-events/game-changed.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/service-events/game-changed.json` | `6e9611f71e9be49902a58bf81f1ecc3846ba1132` | `extensions/lapis-discord/tests/core_fixtures_events.rs` |
| `sidecar/service-events/game-extension-settings-changed.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/service-events/game-extension-settings-changed.json` | `aa0564f1bfbf76abfede7499c56f470aff9ab0fb` | `extensions/lapis-discord/tests/core_fixtures_events.rs` |
| `sidecar/service-events/rich-presence.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/service-events/rich-presence.json` | `7be7ecaa38160fc5520197a1fadc5012077ee1ae` | `extensions/lapis-discord/tests/core_fixtures_events.rs` |
| `sidecar/service-events/run-attributes-changed.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/service-events/run-attributes-changed.json` | `2a8372a43ddef7f23c2ab0df48b47172f4c3ccd3` | `extensions/lapis-discord/tests/core_fixtures_events.rs` |
| `sidecar/service-events/run-ended.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/service-events/run-ended.json` | `9fdff4c9caad1273d1d25eb0597e1992172d343a` | `extensions/lapis-discord/tests/core_fixtures_events.rs` |
| `sidecar/service-events/run-pids-changed.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/service-events/run-pids-changed.json` | `efe1fda1974fbaf503424f37258eb5285aa8def3` | `extensions/lapis-discord/tests/core_fixtures_events.rs` |
| `sidecar/service-events/run-started.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/service-events/run-started.json` | `dc960f202fdcf098b12c3b96ae0a3a55ec321420` | `extensions/lapis-discord/tests/core_fixtures_events.rs` |
| `sidecar/service-events/stats-updated.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/service-events/stats-updated.json` | `755c2dcf7763355f4e8da1ec3ee28493d0b71a62` | `extensions/lapis-discord/tests/core_fixtures_events.rs` |
| `sidecar/service-requests/get-game-not-found.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/service-requests/get-game-not-found.json` | `20a2eed8703225f2ca71f3603180f1fb5370558c` | `extensions/lapis-discord/tests/core_fixtures_requests.rs` |
| `sidecar/service-requests/get-game.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/service-requests/get-game.json` | `a8c1cda94ea6e92bc4b38f169bbf182cf5de538b` | `extensions/lapis-discord/tests/core_fixtures_requests.rs` |
| `sidecar/service-requests/get-presence-text-null.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/service-requests/get-presence-text-null.json` | `aa985e19525f37467f1149e320e91a48b78d5c85` | `extensions/lapis-discord/tests/core_fixtures_requests.rs` |
| `sidecar/service-requests/get-presence-text.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/service-requests/get-presence-text.json` | `3e0c3301111154bf4ea513a472d74b9ba6b42363` | `extensions/lapis-discord/tests/core_fixtures_requests.rs` |
| `sidecar/service-requests/no-library.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/service-requests/no-library.json` | `15cb4b296afe3d9e422438c2968139d9657e59e9` | `extensions/lapis-discord/tests/core_fixtures_requests.rs` |
| `sidecar/service-requests/rate-limited.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/service-requests/rate-limited.json` | `1fe42e05cad8a50caa179a974aafa73e7e27be87` | `extensions/lapis-discord/tests/core_fixtures_requests.rs` |
| `sidecar/service-requests/unknown-method.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/service-requests/unknown-method.json` | `cf27970b7087b39c648b0343aa30ca91b3184ee2` | `extensions/lapis-discord/tests/core_fixtures_requests.rs` |
| `sidecar/presenceText/empty.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/presenceText/empty.json` | `153ae4ca2a07edc3f2b2f62b0830673bf43a2f9e` | `extensions/lapis-meta-steam/tests/presence_conformance.rs` |
| `sidecar/presenceText/english.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/presenceText/english.json` | `cdca80898a1646504d893fb25a62b873c685b4a2` | `extensions/lapis-meta-steam/tests/presence_conformance.rs` |
| `sidecar/presenceText/ok.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/presenceText/ok.json` | `0c2efb86f0cc4e041d7cc4b5b20503d63b16bb50` | `extensions/lapis-meta-steam/tests/presence_conformance.rs` |
| `sidecar/presenceText/over-limit.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/presenceText/over-limit.json` | `a4cc96082f80a7143b97d9174b88a7a68a8737b8` | `extensions/lapis-meta-steam/tests/presence_conformance.rs` |
| `sidecar/presenceText/unsupported.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/presenceText/unsupported.json` | `3807f0365d10a8bfc09ddf03ab84be27a56a5fdf` | `extensions/lapis-meta-steam/tests/presence_conformance.rs` |
| `sidecar/friends/errors.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/friends/errors.json` | `2d47bafa1dea66a4d2acbb04e72dbf05b6bac260` | `extensions/lapis-p2p-friends/tests/contract_replay.rs` |
| `sidecar/friends/forget-peer.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/friends/forget-peer.json` | `70a00aed5ebab752dd084fdc2d13e8763ce70dec` | `extensions/lapis-p2p-friends/tests/contract_replay.rs` |
| `sidecar/friends/notifications.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/friends/notifications.json` | `1358dd9a3b9094ae5e4a716484630d223f843849` | `extensions/lapis-p2p-friends/tests/contract_replay.rs` |
| `sidecar/friends/pair.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/friends/pair.json` | `9bef31bb4595f0cdaee1dfb05ee685c512dd04ac` | `extensions/lapis-p2p-friends/tests/contract_replay.rs` |
| `sidecar/friends/send-own.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/friends/send-own.json` | `1a7bcb98b8688358db6a4043648f96b2a8d41470` | `extensions/lapis-p2p-friends/tests/contract_replay.rs` |
| `sidecar/friends/send.json` | `v0.1.0-beta.12` | `protocol/v1/fixtures/sidecar/friends/send.json` | `9d146d54704333918d95478fc798ea41e76bcd21` | `extensions/lapis-p2p-friends/tests/contract_replay.rs` |

`too-wide.json` is core's canonical list of save and config folders too wide for one game
(`rules.tooWide`), with the anchors and judged cases; its meaning is in lapis-core's
`protocol/v1/fixtures/README.md` ("Too-wide rules").

### Remote exchanges

The Remote `sidecar/` files (every folder except `friends/`, `initialize/service*.json`,
`service-events/`, `service-requests/` and `presenceText/`) are core's Remote sidecar
exchanges. The remote-store conformance tests replay each one against the sidecar in process
and adapt only what a real store cannot echo: the `config` of a `configure` is replaced by a
working one (an `fs` folder in a temp dir, or `gdrive` for the OAuth cases), the placeholder
hashes `aaaa…`/`bbbb…` become BLAKE3 hashes of real content, `path` becomes a temp path, the
fixture's cursors and `authUrl` are replaced by the ones the store returned, `progress`
notifications are optional, and error `message`s are not compared. `initialize/protocol-mismatch`
describes host behaviour (the sidecar answers 1, not 2), and `remote-notifications` lists
notifications this store never sends (`remoteChanged`, `statusChanged`): both are checked for
shape against the crate's wire types, not replayed literally. `pullOps/settings-ops` (settings
maps: a `gameExtensionSettings` object, a `null` value, a tombstone, an `extensionConfig` and a
`hostSettings` op) is pushed through `pushOps` with the fixture's ops and pulled back: every op
comes back unchanged, and only the cursor is the store's own.

`lapis-p2p-sync` replays every Remote file through its in-process wire with a scripted
backend (its `tests/conformance.rs` guard fails on an uncovered file and lists the non-Remote
files explicitly): `initialize/ok` is prepended when a fixture does not start with it,
`progress` is optional and error messages are not compared. `authorize/*`, `unlock/*` and
`lock/ok` (methods it does not have) and `initialize/protocol-mismatch` are checked for shape
only; `configure/invalid-config` and `status/auth-required` replay error and status shapes it
never produces itself; `pullOps/settings-ops` is answered by the scripted backend with the
fixture's ops, which reach the host unchanged.

### Service exchanges

`initialize/service.json`, `initialize/service-language.json`, `service-events/*` and
`service-requests/*` are the `Service` kind's exchanges; `lapis-discord` replays them in
process with its test engine. Event fixtures are sent as they are (after
`initialize/service`); `statsUpdated` is an event the service does not subscribe to and must
ignore. In `service-requests/*` the sidecar is the caller: its request must equal the
fixture's `expect` apart from `id` (and the `gameId`, which the test chooses through a
`runStarted`), and the fixture's `send` is answered with the id the sidecar used.
`unknown-method` (`x.unknown`, a method the sidecar never calls) is checked for shape and
error classification only. Its `tests/core_fixtures_initialize.rs` guard fails on an
uncovered Service file.

### presenceText exchanges

`presenceText/*` are a metadata provider's `presenceText` answers; `lapis-meta-steam` sends
each fixture's request with `capability` rewritten to `metadata:steam` and `externalId` to
`440` (the provider refuses another capability or a non-Steam id), answers from its recorded
Steam fixtures, and checks the answer reads as core's `PresenceText` within core's limits.
`over-limit` and `unsupported` describe host behaviour: they are checked against the
provider's own limit handling (an over-long value is dropped, never sent) and its `-32601`
answer shape.

The files are copied byte-for-byte (`git hash-object` must print the blob above) and never
edited here. At every lapis-core bump they are copied again from the new tag, together with
this note.

### Friends exchanges

`friends/*` are the friends Service's exchanges, replayed by `lapis-p2p-friends`. Core's ids
(`peer-a`, `peer-b`) and pairing text are placeholders a lapis-p2p device cannot have, so the
replay renames them to the fake network's (`tests/support/setup.rs`). `errors` lists errors of
unrelated situations: the sidecar replays the `friends.pair-rejected` and `friends.bad-request`
steps, and every error is checked against the sidecar's own code table.
