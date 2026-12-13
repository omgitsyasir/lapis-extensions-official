# lapis-p2p extension

Official Lapis extension that lets friends send installed games and extensions to each
other over a peer-to-peer link.

- Kind: `Acquisition`, provides `acquisition:p2p`, permission `network`.
- Ships two programs: the pinned `lapis-p2p` daemon (Go, MPL-2.0, release v0.1.0, tier
  `standard`) and the `lapis-p2p-acquire` sidecar (Rust, this repo).
- The launcher (not lapis-core) starts and supervises the daemon. The sidecar only drives
  it for one acquire.

## Status

Design only. The implementation is milestone M3b (sidecar and packaging); the launcher
side is L5. Nothing in this folder builds yet.

## Documents

- [DESIGN.md](DESIGN.md): the full design (package layout, daemon lifecycle, offers,
  acquire flow, trust model, launcher needs, proposed lapis-core changes, acceptance).

The roadmap's planned path `docs/lapis-p2p-extension.md` was replaced by `DESIGN.md`
in this folder.
