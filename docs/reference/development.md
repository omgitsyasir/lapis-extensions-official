# Development

How to build, test and check this repo. The surfaces themselves are in the
[reference index](README.md).

## `just` recipes

| Recipe | Purpose (from the `justfile`) |
| :--- | :--- |
| `just verify` | Check dependency licenses, then run formatting, lints and tests across the workspace: `just licenses`, `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked`. All offline. The tests include the orphan-module check (`tools/docs-check/src/orphans.rs`): every `.rs` under `extensions/*/src`, `tools/*/src` and `shared/*/src` must be reached by a `mod` declaration (cfg-gated ones count). |
| `just licenses` | `cargo deny --locked check licenses`: fails if any dependency's license is not allowed by `deny.toml` (see [The license check](#the-license-check)); part of `just verify`, so CI and `just ship-push` run it. Needs `cargo-deny`. |
| `just docs-check` | Check `docs/reference` against the code surface (non-blocking until P2; offline). See [`just docs-check`](README.md#just-docs-check). |
| `just stage <ext> <platform> [out]` | Stage the release tree of an extension (`lapis-meta-steam` or `lapis-p2p`) for a platform (`windows` or `linux`) under `target/staging`. |
| `just package <ext> <platform>` | Stage, pack and verify `dist/<ext>/lapis-extension-<platform>.zip` (needs `LAPIS_EXTPACK` or `lapis-extpack` on `PATH`; no key). |
| `just prompt-worker` | Print a ready-to-paste Worker handoff prompt from `.lapis/plan.json`. |
| `just prompt-auditor` | Print a ready-to-paste Auditor handoff prompt. |
| `just ship-push "<message>"` | Verify the audit passed, re-run checks, clean transient `.lapis` files, commit and push to `dev`. |

`just verify` needs `cargo-deny` (`cargo install cargo-deny --locked`); without it `just licenses`
stops with `cargo-deny not found: cargo install cargo-deny --locked`. CI installs it in the `verify`
workflow.

Every non-trivial change follows the Planner → Worker → Auditor flow in
[CLAUDE.md](../../CLAUDE.md).

## The license check

`just licenses` runs `cargo deny --locked check licenses` with `deny.toml` at the repo root. It
checks the license of every package in the dependency graph for both targets the extensions build
for (`x86_64-pc-windows-msvc` and `x86_64-unknown-linux-gnu`, under `[graph] targets`), so
Linux-only dependencies are checked on Windows too, and the other way round. It reads
`cargo metadata` and cargo-deny's bundled SPDX data only, so it stays offline.

- Only permissive licenses are allowed (`[licenses] allow`): `MIT`, `Apache-2.0`, `BSD-2-Clause`,
  `BSD-3-Clause`, `ISC`, `Zlib`, `Unicode-3.0`. Nothing copyleft or weak-copyleft (GPL, LGPL,
  AGPL, MPL, EPL, CDDL, ...) goes on the list: a dependency that needs one is replaced, not
  allowed.
- Two crates have a per-crate exception (`[[licenses.exceptions]]`) for their sole license
  instead of a global allow:
  - `tiny-keccak`: `CC0-1.0`, a public-domain dedication that grants no patent license (reached
    via `opendal-service-s3` in `lapis-remote-store`).
  - `webpki-roots`: `CDLA-Permissive-2.0`, a permissive data license for the Mozilla CA root
    data (reached via `ureq` in `lapis-meta-steam` and lapis-core's `lapis-extensions`).
- `unused-allowed-license = "allow"`: the allow-list is kept identical across the Lapis repos, so
  an entry no crate here uses yet is not an error.
- Our own crates are `publish = false` and skipped (`[licenses.private] ignore = true`); they are
  `MIT OR Apache-2.0`. This also skips the `lapis-core` git crates.
- Changing `allow` or `exceptions` needs a reason in the commit message (which crate needs the
  license, and why it is permissive).
- Only the licenses check runs; cargo-deny's advisories, bans and sources checks are not part of
  `just verify` (bans is left out because today's graph has about 21 duplicate-version warnings).

## Pinned lapis-core

Everything that uses `lapis-core` pins the tag `v0.1.0-beta.10`:

- `extensions/lapis-meta-steam/Cargo.toml`: dev-dependencies `lapis-domain` and
  `lapis-extensions`.
- `extensions/lapis-p2p/Cargo.toml`: dev-dependencies `lapis-domain` and `lapis-fs`.
- `extensions/lapis-p2p-sync/Cargo.toml`: dev-dependency `lapis-domain` (its
  `tests/manifest.rs` and `tests/backend_status.rs` check the manifest templates and the status
  shape with core's types).
- `extensions/lapis-remote-store/Cargo.toml`: dev-dependency `lapis-domain` (its
  `tests/manifest.rs` checks the manifest templates and `instanceSchema` with core's types).
- `extensions/lapis-discord/Cargo.toml`: dev-dependency `lapis-domain` (its
  `tests/schemas.rs`, `tests/settings_launcher.rs` and `tests/manifest.rs` check the two
  settings schemas and the manifest templates with core's checkers and `SERVICE_EVENTS`).
- `extensions/lapis-p2p-friends/Cargo.toml`: dev-dependency `lapis-domain` (its `tests/manifest.rs`
  reads the manifest templates with core's types; the permission `friends` is unknown at
  beta.10, and that gap is pinned by a test).
- `.github/workflows/package-check.yml`: the default of `LAPIS_CORE_REF` (the repo variable of
  the same name overrides it), used to build `lapis-extpack`.
- `.github/workflows/release.yml`: `uses: .../extension-release.yml@v0.1.0-beta.10` and
  `core-ref: 'v0.1.0-beta.10'`.

`extensions/lapis-remote-store` uses `lapis-core` only in tests. It pins two lines for Rust 1.90:
OpenDAL 0.57 (0.59 needs Rust 1.91, 0.60 needs 1.95) and keyring 3.6. `just stage` and
`just package` accept it (`lapis-remote-store <windows|linux>`); its kind `Remote` needs a
`lapis-extpack` of `v0.1.0-beta.9` or later.

`extensions/lapis-discord` uses `lapis-core` only in tests. `just stage` and `just package`
accept it (`lapis-discord <windows|linux>`); its kind `Service` with the `library` permission,
`service.events` and an inline `gameSettingsSchema` needs a `lapis-extpack` of
`v0.1.0-beta.10` or later.

`extensions/lapis-p2p-friends` is contract-first and not released: `just stage` and `just package`
do not list it (core beta.10 does not know its permission `friends`). Its in-process fake
network (`src/fake/`) sits behind the cargo feature `fake`, off in the shipped binary; every
test binary gets it through a self dev-dependency, so `cargo test --workspace` enables it
without any flag. `cargo build --release -p lapis-p2p-friends` does not contain it.

`Cargo.lock` holds five crates from the `lapis-core` git source: `lapis-domain`,
`lapis-extensions`, `lapis-fs`, and the transitive `lapis-store` and `lapis-transfers`, one
copy each. A bump changes all of the places above together, in one commit, with the updated `Cargo.lock`.
It also refreshes `fixtures/core/too-wide.json` and `fixtures/core/sidecar/` from the new tag
(byte-for-byte, with their `fixtures/core/README.md` note) and the "mirror of lapis-core" comments in
`extensions/lapis-meta-steam/src/map/{save_rules,config_rules,wide_anchor,save_paths}.rs`.

## Building against an unreleased local lapis-core

To try this repo against a local `lapis-core` checkout before a tag exists:

1. Put the checkout next to this repo, at `../lapis-core`.
2. Copy `.cargo/config.toml.example` to `.cargo/config.toml`. The copy is gitignored. It
   patches all five `lapis-core` crates (`lapis-domain`, `lapis-extensions`, `lapis-fs`,
   `lapis-store`, `lapis-transfers`) to `../lapis-core/crates/<crate>`; patching only the direct
   ones would put two copies of `lapis-domain` in the graph.
3. Build and test without `--locked` (for example `cargo test --workspace`): the patch changes
   `Cargo.lock`, so `just verify` (which uses `--locked`) fails while it is active.
4. Check the patch took: `cargo tree -e dev -i lapis-domain` shows a path source
   (`(F:\Projects\lapis-core\crates\lapis-domain)` or similar) instead of the git tag.
5. Never commit that `Cargo.lock`. Delete `.cargo/config.toml` and restore `Cargo.lock`
   (`git checkout Cargo.lock`) to go back to the pin.

CI and `just verify` always use the pinned tag.

## Offline tests and fixtures

- Tests read committed fixtures only: `fixtures/steam/` (Steam answers and expected outputs for
  `lapis-meta-steam`) and `fixtures/p2p/` (fake-daemon scenarios and a small game tree for
  `lapis-p2p`) and `fixtures/p2p-friends/contract/` (provisional, contract-derived `lapis-p2p-friends` wire
  fixtures, replaced by core's at beta.11) and `fixtures/core/` (copies of lapis-core protocol fixtures at the pinned tag,
  read by `lapis-meta-steam`'s `tests/too_wide.rs` and, for `sidecar/`, by
  `lapis-remote-store`'s `tests/conformance_*.rs`).
- `fixtures/mock_dumps/` is gitignored: raw local Steam dumps that some fixtures were trimmed
  from. No test or build step reads it; the tests behave the same without it.
- `shared/` is reserved for shared Rust helper crates and is empty for now.

## Ignored live and local tests

These are `#[ignore]` and never run in `just verify`:

| Test | Run with | Needs |
| :--- | :--- | :--- |
| `lapis-meta-steam` smoke tests against Steam | `cargo test -p lapis-meta-steam -- --ignored` | the internet |
| the keyed achievements smoke test | same | a key in `STEAM_WEB_API_KEY`, else `F:\Projects\.secrets\steam-webapi-key.txt`; skipped without one |
| `lapis-remote-store` real OS keychain | `cargo test -p lapis-remote-store --test keychain -- --ignored` | an OS keychain (Linux: a running Secret Service) |
| `lapis-p2p` two-daemon loopback tests | `cargo test -p lapis-p2p --test loopback -- --ignored` | `LAPIS_P2P_BIN`, the path to a lapis-p2p v0.1.0 daemon binary |

Keys are never hardcoded, logged or committed. `lapis-remote-store` has no live cloud test:
its wire tests use the memory and fs backends, a fake token endpoint and 127.0.0.1 sockets.

## Running the remote-store sidecar by hand

`cargo build -p lapis-remote-store` builds `target/debug/lapis-remote-store(.exe)`. It reads one
JSON-RPC object per line on stdin and answers on stdout; for example, with an unencrypted
folder remote (no keychain needed):

```text
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":1,"kind":"Remote","deviceId":"dev-1","engineVersion":"manual","remoteIds":["r1"],"hostParams":{}}}
{"jsonrpc":"2.0","id":2,"method":"configure","params":{"remoteId":"r1","config":{"backend":"fs","root":"/tmp/lapis-remote","encryption":"none"},"secrets":{}}}
{"jsonrpc":"2.0","id":3,"method":"status","params":{"remoteId":"r1"}}
{"jsonrpc":"2.0","method":"shutdown"}
```

Diagnostics go to stderr. The methods are in
[lapis-remote-store/methods.md](lapis-remote-store/methods.md).

## Packaging

Packaging uses `LAPIS_EXTPACK` (or `lapis-extpack` on `PATH`) and needs no key; see
"Packaging and releases" in the [root README](../../README.md#packaging-and-releases).
