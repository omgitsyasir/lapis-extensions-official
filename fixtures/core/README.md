# lapis-core fixtures

Copies of lapis-core's published protocol fixtures, kept here so that tests run offline and
never read a lapis-core checkout or the network.

| File | lapis-core tag | Path there | Git blob | Read by |
| :--- | :--- | :--- | :--- | :--- |
| `too-wide.json` | `v0.1.0-beta.9` | `protocol/v1/fixtures/rules/too-wide.json` | `a8d9b51f49f50b215d2fc68a195a9c1f9ffd94b4` | `extensions/lapis-meta-steam/tests/too_wide.rs` |
| `sidecar/initialize/ok.json` | `v0.1.0-beta.9` | `protocol/v1/fixtures/sidecar/initialize/ok.json` | `f872b43daedfcf28ffe34d02eed8f95f57ef4b4c` | `extensions/lapis-remote-store/tests/conformance_setup.rs`, `extensions/lapis-p2p-sync/tests/conformance.rs` |
| `sidecar/initialize/host-params.json` | `v0.1.0-beta.9` | `protocol/v1/fixtures/sidecar/initialize/host-params.json` | `a9c5e298b6e61518b53a9963e682e3ffdf163365` | `extensions/lapis-remote-store/tests/conformance_setup.rs`, `extensions/lapis-p2p-sync/tests/conformance.rs` |
| `sidecar/initialize/protocol-mismatch.json` | `v0.1.0-beta.9` | `protocol/v1/fixtures/sidecar/initialize/protocol-mismatch.json` | `3a5d1e6ab66e8b56a314588e49f52cfe0bf77927` | `extensions/lapis-remote-store/tests/conformance_setup.rs`, `extensions/lapis-p2p-sync/tests/conformance.rs` |
| `sidecar/configure/ok.json` | `v0.1.0-beta.9` | `protocol/v1/fixtures/sidecar/configure/ok.json` | `ff58eef28de1b7b73d9f5f34d1cfc9f440e8ccfd` | `extensions/lapis-remote-store/tests/conformance_setup.rs`, `extensions/lapis-p2p-sync/tests/conformance.rs` |
| `sidecar/configure/host-params.json` | `v0.1.0-beta.9` | `protocol/v1/fixtures/sidecar/configure/host-params.json` | `75a9abe41337cc6ced6707d60d2f8d15a6ae8d76` | `extensions/lapis-remote-store/tests/conformance_setup.rs`, `extensions/lapis-p2p-sync/tests/conformance.rs` |
| `sidecar/configure/invalid-config.json` | `v0.1.0-beta.9` | `protocol/v1/fixtures/sidecar/configure/invalid-config.json` | `9a0d00c5f18d809d1cc01b7fbe7529090f9df28f` | `extensions/lapis-remote-store/tests/conformance_setup.rs`, `extensions/lapis-p2p-sync/tests/conformance.rs` |
| `sidecar/forget/ok.json` | `v0.1.0-beta.9` | `protocol/v1/fixtures/sidecar/forget/ok.json` | `86221a7795752997ab36b160b01f3df478abdfa4` | `extensions/lapis-remote-store/tests/conformance_setup.rs`, `extensions/lapis-p2p-sync/tests/conformance.rs` |
| `sidecar/authorize/ok.json` | `v0.1.0-beta.9` | `protocol/v1/fixtures/sidecar/authorize/ok.json` | `3fa9f1bc43da9170d18997382e1e217740e151b2` | `extensions/lapis-remote-store/tests/conformance_setup.rs`, `extensions/lapis-p2p-sync/tests/conformance.rs` |
| `sidecar/authorize/denied.json` | `v0.1.0-beta.9` | `protocol/v1/fixtures/sidecar/authorize/denied.json` | `80bb62093e4835571ae89ac3d1ba036efa40a07e` | `extensions/lapis-remote-store/tests/conformance_setup.rs`, `extensions/lapis-p2p-sync/tests/conformance.rs` |
| `sidecar/test/ok.json` | `v0.1.0-beta.9` | `protocol/v1/fixtures/sidecar/test/ok.json` | `14832de5ab9614944f09b4c703815188ce43356d` | `extensions/lapis-remote-store/tests/conformance_setup.rs`, `extensions/lapis-p2p-sync/tests/conformance.rs` |
| `sidecar/unlock/ok.json` | `v0.1.0-beta.9` | `protocol/v1/fixtures/sidecar/unlock/ok.json` | `03692ee0d76ecaf11fe805d4a97afdb3460a40f7` | `extensions/lapis-remote-store/tests/conformance_setup.rs`, `extensions/lapis-p2p-sync/tests/conformance.rs` |
| `sidecar/unlock/not-initialized.json` | `v0.1.0-beta.9` | `protocol/v1/fixtures/sidecar/unlock/not-initialized.json` | `6d61e815b0574ff81d2d768ee4a309568c23b921` | `extensions/lapis-remote-store/tests/conformance_setup.rs`, `extensions/lapis-p2p-sync/tests/conformance.rs` |
| `sidecar/lock/ok.json` | `v0.1.0-beta.9` | `protocol/v1/fixtures/sidecar/lock/ok.json` | `78454b5b70a1735ec54debd3af963adec220896a` | `extensions/lapis-remote-store/tests/conformance_setup.rs`, `extensions/lapis-p2p-sync/tests/conformance.rs` |
| `sidecar/status/ok.json` | `v0.1.0-beta.9` | `protocol/v1/fixtures/sidecar/status/ok.json` | `1ccd53c8b2db99822321001205cc2671f265d4ee` | `extensions/lapis-remote-store/tests/conformance_setup.rs`, `extensions/lapis-p2p-sync/tests/conformance.rs` |
| `sidecar/status/auth-required.json` | `v0.1.0-beta.9` | `protocol/v1/fixtures/sidecar/status/auth-required.json` | `51bfd6780f6d10e7c778444dd4373558b2dfb3fa` | `extensions/lapis-remote-store/tests/conformance_setup.rs`, `extensions/lapis-p2p-sync/tests/conformance.rs` |
| `sidecar/pushOps/ok.json` | `v0.1.0-beta.9` | `protocol/v1/fixtures/sidecar/pushOps/ok.json` | `a9fa57db68417cf21094e741661ba9a7bf820120` | `extensions/lapis-remote-store/tests/conformance_sync.rs`, `extensions/lapis-p2p-sync/tests/conformance_sync.rs` |
| `sidecar/pullOps/pages.json` | `v0.1.0-beta.9` | `protocol/v1/fixtures/sidecar/pullOps/pages.json` | `41a1888a1cd8ca3b1c6a01956390b0ffe6f3126d` | `extensions/lapis-remote-store/tests/conformance_sync.rs`, `extensions/lapis-p2p-sync/tests/conformance_sync.rs` |
| `sidecar/pullOps/cursor-expired.json` | `v0.1.0-beta.9` | `protocol/v1/fixtures/sidecar/pullOps/cursor-expired.json` | `5ef9d326e6bcdd59623ac67fd0572fda18487ba8` | `extensions/lapis-remote-store/tests/conformance_sync.rs`, `extensions/lapis-p2p-sync/tests/conformance_sync.rs` |
| `sidecar/hasBlobs/ok.json` | `v0.1.0-beta.9` | `protocol/v1/fixtures/sidecar/hasBlobs/ok.json` | `4a4db405302c1e54cad380e1e3a4996cdefe9413` | `extensions/lapis-remote-store/tests/conformance_sync.rs`, `extensions/lapis-p2p-sync/tests/conformance_sync.rs` |
| `sidecar/putBlob/ok.json` | `v0.1.0-beta.9` | `protocol/v1/fixtures/sidecar/putBlob/ok.json` | `302a7170d913dbafeac088bf9563c87bcc37c503` | `extensions/lapis-remote-store/tests/conformance_sync.rs`, `extensions/lapis-p2p-sync/tests/conformance_sync.rs` |
| `sidecar/getBlob/ok.json` | `v0.1.0-beta.9` | `protocol/v1/fixtures/sidecar/getBlob/ok.json` | `0cc752dd9898a6ddebffbd5dd381819de4e64154` | `extensions/lapis-remote-store/tests/conformance_sync.rs`, `extensions/lapis-p2p-sync/tests/conformance_sync.rs` |
| `sidecar/getBlob/not-found.json` | `v0.1.0-beta.9` | `protocol/v1/fixtures/sidecar/getBlob/not-found.json` | `bfb1f9ac7d0928c3499af6554f04b9f00faeb176` | `extensions/lapis-remote-store/tests/conformance_sync.rs`, `extensions/lapis-p2p-sync/tests/conformance_sync.rs` |
| `sidecar/remote-cancel/cancel.json` | `v0.1.0-beta.9` | `protocol/v1/fixtures/sidecar/remote-cancel/cancel.json` | `cef0b303bdd7b1bc7961466e9e87b274e63dbe95` | `extensions/lapis-remote-store/tests/conformance_sync.rs`, `extensions/lapis-p2p-sync/tests/conformance_sync.rs` |
| `sidecar/remote-notifications/notifications.json` | `v0.1.0-beta.9` | `protocol/v1/fixtures/sidecar/remote-notifications/notifications.json` | `2f6c07486044cd5097a552ace5f1436879507a82` | `extensions/lapis-remote-store/tests/conformance_sync.rs`, `extensions/lapis-p2p-sync/tests/conformance_sync.rs` |
| `sidecar/shutdown/ok.json` | `v0.1.0-beta.9` | `protocol/v1/fixtures/sidecar/shutdown/ok.json` | `2241bc57a48c57edef5384ee2a1f1e3be999eb00` | `extensions/lapis-remote-store/tests/conformance_setup.rs`, `extensions/lapis-p2p-sync/tests/conformance.rs` |

`too-wide.json` is core's canonical list of save and config folders too wide for one game
(`rules.tooWide`), with the anchors and judged cases; its meaning is in lapis-core's
`protocol/v1/fixtures/README.md` ("Too-wide rules").

The `sidecar/` files are core's Remote sidecar exchanges (`protocol/v1/fixtures/sidecar/`,
all of them except `initialize/service.json`, which is the `Service` kind). The remote-store
conformance tests replay each one against the sidecar in process and adapt only what a real
store cannot echo: the `config` of a `configure` is replaced by a working one (an `fs` folder
in a temp dir, or `gdrive` for the OAuth cases), the placeholder hashes `aaaa…`/`bbbb…` become
BLAKE3 hashes of real content, `path` becomes a temp path, the fixture's cursors and
`authUrl` are replaced by the ones the store returned, `progress` notifications are optional,
and error `message`s are not compared. `initialize/protocol-mismatch` describes host
behaviour (the sidecar answers 1, not 2), and `remote-notifications` lists notifications this
store never sends (`remoteChanged`, `statusChanged`): both are checked for shape against the
crate's wire types, not replayed literally.

`lapis-p2p-sync` replays every one of them through its in-process wire with a scripted
backend (its `tests/conformance.rs` guard fails on an uncovered file): `initialize/ok` is
prepended when a fixture does not start with it, `progress` is optional and error messages are
not compared. `authorize/*`, `unlock/*` and `lock/ok` (methods it does not have) and
`initialize/protocol-mismatch` are checked for shape only; `configure/invalid-config` and
`status/auth-required` replay error and status shapes it never produces itself.

The files are copied byte-for-byte (`git hash-object` must print the blob above) and never
edited here. At every lapis-core bump they are copied again from the new tag, together with
this note.
