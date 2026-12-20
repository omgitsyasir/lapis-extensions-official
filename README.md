# lapis-extensions-official

Official bundled extensions for [Lapis Launcher](https://github.com/omgitsyasir/lapis-launcher) and [lapis-core](https://github.com/omgitsyasir/lapis-core).

> **Branch:** `lapis-ext-gpui` · **Version:** `0.1.0-gpui.1` · **License:** `MIT OR Apache-2.0`
>
> This branch provides the **3 core non-P2P official extensions** for `lapis-launcher-gpui` (`0.1.0-gpui.1`) and `lapis-core-gpui`. All P2P extensions (`lapis-p2p`, `lapis-p2p-sync`, `lapis-p2p-friends`) have been removed on this branch.

---

## Official Extensions

| Extension | Kind | Role & Highlights |
| :--- | :--- | :--- |
| [`lapis-acquire-depot`](extensions/lapis-acquire-depot) | `Acquisition` | Steam depot acquisition: user-supplied manifest sources + depot keys, PICS depot filtering, delta updates (verify/update reuse), launch-action discovery; native Rust downloader (`steam-depot-downloader-mod`, no .NET). No sources ship with it. GPL-2.0-only. |
| [`lapis-meta-steam`](extensions/lapis-meta-steam) | `MetadataProvider` | Steam catalogue search, game metadata, artwork URLs, and achievement schema provider. |
| [`lapis-discord`](extensions/lapis-discord) | `Service` | Discord Rich Presence long-lived sidecar (`library` permission) with **fixed Windows named-pipe detection**, automatic reconnect supervisor, privacy controls, per-game overrides, and **`SET_ACTIVITY` standard RPC fallback**. |
| [`lapis-remote-store`](extensions/lapis-remote-store) | `Remote` | Remote & cloud sync store supporting **Local/NAS**, **WebDAV**, **S3**, and **Google Drive** (plus OneDrive/Dropbox via Apache OpenDAL) with client-side encryption enabled by default. |

### Repository Layout

- `extensions/lapis-discord/` — Discord Rich Presence service sidecar (`src/ipc.rs`, `src/presence.rs`, `src/service.rs`, `src/wire.rs`).
- `extensions/lapis-meta-steam/` — Steam metadata and achievement schema sidecar.
- `extensions/lapis-remote-store/` — OpenDAL remote storage & encrypted save/sync store (`Local/NAS`, `WebDAV`, `S3`, `Google Drive`, `OneDrive`, `Dropbox`).
- `fixtures/` — Deterministic offline test fixtures (`steam/`, `core/`); `fixtures/mock_dumps/` is gitignored for local dumps only.
- `tools/docs-check/` — Offline surface verification tool (`just docs-check`, not shipped).
- `docs/reference/` — Public surface reference ([index](docs/reference/README.md), [development](docs/reference/development.md)).
- `packaging/` — Cross-platform release staging scripts (`stage.ps1`, `stage.sh`).

---

## Verification & Checks

Requires Rust **1.90+**, `#![forbid(unsafe_code)]`, and `clippy::all` denied workspace-wide:

```sh
just verify       # cargo-deny license check, fmt check, clippy -D warnings, and workspace tests (offline)
just licenses     # verify dependency licenses against deny.toml (requires `cargo install cargo-deny --locked`)
just docs-check   # compare docs/reference/ against extracted code surfaces
```

---

## Packaging & Releases

The staged directory tree for extension `E` and platform `P` (`windows` or `linux`) is written to `target/staging/E/P`:

```text
lapis-discord:
  bin/lapis-discord[.exe]
  LICENSE-MIT
  LICENSE-APACHE

lapis-meta-steam:
  bin/lapis-meta-steam[.exe]
  LICENSE-MIT
  LICENSE-APACHE

lapis-remote-store:
  bin/lapis-remote-store[.exe]
  LICENSE-MIT
  LICENSE-APACHE
```

- `just stage <ext> <platform>` builds and stages the release tree (host platform).
- `just package <ext> <platform>` stages, packs, and verifies `dist/<ext>/lapis-extension-<platform>.zip` using `LAPIS_EXTPACK` (or `lapis-extpack` on `PATH`). Build `lapis-extpack` with `cargo build --release -p lapis-extpack` in `lapis-core`.
- Packages are integrity-checked via per-file BLAKE3 hashes and sizes recorded in the packed manifest (see `lapis-core` [`protocol/v1/lapis-extension-package.md`](https://github.com/omgitsyasir/lapis-core/blob/lapis-core-gpui/protocol/v1/lapis-extension-package.md)).
- The `package-check` CI workflow packs and verifies all three extensions (`lapis-discord`, `lapis-meta-steam`, `lapis-remote-store`) on Windows and Linux on every push and pull request.

### Installing from Lapis Launcher

| Extension | `tagPrefix` |
| :--- | :--- |
| `lapis-discord` | `lapis-discord-` |
| `lapis-meta-steam` | `lapis-meta-steam-` |
| `lapis-remote-store` | `lapis-remote-store-` |

Leave `assetPattern` at its default (`lapis-extension-{platform}.zip`). Bundled pins live in `lapis-launcher`'s `bundled-extensions.json` and are fetched and SHA-256 verified via `just fetch-extensions`.
