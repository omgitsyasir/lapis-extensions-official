# lapis-p2p extension

Official Lapis extension that lets friends send installed games and extensions to each
other over a peer-to-peer link.

- Kind: `Acquisition`, provides `acquisition:p2p`, permission `network`.
- Ships two programs: the pinned `lapis-p2p` daemon (Go, MPL-2.0, release v0.2.0, tier
  `standard`) and the `lapis-p2p-acquire` sidecar (Rust, this repo).
- The launcher (not lapis-core) starts and supervises the daemon. The sidecar only drives
  it for one acquire.

## Status

The M3b sidecar `lapis-p2p-acquire` is implemented in this crate (`cargo test -p lapis-p2p`;
the two-daemon loopback tests are `#[ignore]` and need `LAPIS_P2P_BIN`). Packaging is done (M2c; see
"Packaging and releases" in the [root README](../../README.md)); the launcher side is L5.

The device-group Remote library (`src/group/`, P5-ext-02a, no wire layer yet) is tested
offline against a fake daemon mesh: `cargo test -p lapis-p2p --test group_sync` (also
`group_api`, `group_membership`, `group_outbox`, `group_blobs`).

## Documents

- [DESIGN.md](DESIGN.md): the full design (package layout, daemon lifecycle, offers,
  acquire flow, trust model, launcher needs, proposed lapis-core changes, acceptance).
- [group.md](../../docs/reference/lapis-p2p/group.md): the device-group Remote library.

The roadmap's planned path `docs/lapis-p2p-extension.md` was replaced by `DESIGN.md`
in this folder.
