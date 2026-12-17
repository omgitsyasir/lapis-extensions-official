# lapis-extensions-official

Official extensions for [Lapis](https://github.com/omgitsyasir/lapis-core): the extensions the
Lapis launcher bundles. A bundled extension is installed and updated from the launcher's bundle
and can be disabled, not uninstalled; anything else a player adds (GitHub release, file or folder)
is an added extension.

- `extensions/lapis-discord/`: Discord Rich Presence: a `Service` extension, one long-lived sidecar on the core Service protocol v1 (lapis-core v0.1.0-beta.12) with the `library` permission.
- `extensions/lapis-meta-steam/`: Steam metadata and achievement schema provider.
- `extensions/lapis-p2p/`: peer-to-peer game transfer (sidecar plus the pinned `lapis-p2p` daemon).
- `extensions/lapis-p2p-friends/`: friends transport: a `Service` extension with the `network` and `friends` permissions, over the `lapis-p2p` daemon (messages are `unreachable` until the daemon's app channel is wired).
- `extensions/lapis-p2p-sync/`: device-group Remote for sync (the user's own devices): a `Remote` extension, one long-lived sidecar speaking the core Remote protocol v1 over the `lapis-p2p` daemon the launcher supervises; a separate package from `lapis-p2p`.
- `extensions/lapis-remote-store/`: cloud remote store for sync (S3, Google Drive, OneDrive, Dropbox, WebDAV via OpenDAL; client-side encryption): a `Remote` extension, one long-lived sidecar speaking the core Remote protocol v1 (lapis-core v0.1.0-beta.12).
- `shared/`: reserved for shared Rust helper crates; currently empty.
- `fixtures/`: committed offline fixtures for deterministic tests (`steam/`, `p2p/`, `core/`:
  copies of lapis-core protocol fixtures);
  `fixtures/mock_dumps/` is gitignored local raw dumps, not read by any test.
- `tools/docs-check/`: the `just docs-check` tool (not shipped).
- `docs/reference/`: reference for every public surface ([index](docs/reference/README.md),
  [development](docs/reference/development.md)).
- `packaging/`: staging scripts and the vendored daemon licence and hash pin.

Run `just verify` (the license check `just licenses`, needs `cargo install cargo-deny --locked`;
format, clippy with `-D warnings`, tests; all offline).
`just docs-check` compares `docs/reference/` with the code (non-blocking until P2).

## Packaging and releases

The staged tree of extension `E` for platform `P` (`windows` or `linux`) is `target/staging/E/P`:

```
lapis-discord:
  bin/lapis-discord[.exe]
  LICENSE-MIT
  LICENSE-APACHE

lapis-meta-steam:
  bin/lapis-meta-steam[.exe]
  LICENSE-MIT
  LICENSE-APACHE

lapis-p2p:
  bin/lapis-p2p-acquire[.exe]
  bin/lapis-p2p[.exe]
  LICENSE-MIT
  LICENSE-APACHE
  LICENSES/lapis-p2p-MPL-2.0.txt
  LICENSES/lapis-p2p-NOTICE

lapis-p2p-friends:
  bin/lapis-p2p-friends[.exe]
  LICENSE-MIT
  LICENSE-APACHE

lapis-p2p-sync:
  bin/lapis-p2p-sync[.exe]
  LICENSE-MIT
  LICENSE-APACHE

lapis-remote-store:
  bin/lapis-remote-store[.exe]
  LICENSE-MIT
  LICENSE-APACHE
```

- `just stage <ext> <platform>` builds and stages that tree (host platform only).
- `just package <ext> <platform>` stages, then packs and verifies
  `dist/<ext>/lapis-extension-<platform>.zip` from `extensions/<ext>/lapis-extension.<platform>.json`.
  It needs only `LAPIS_EXTPACK` (path to a `lapis-extpack` binary) or `lapis-extpack` on `PATH`.
  Build the tool with `cargo build --release -p lapis-extpack` in `lapis-core` at v0.1.0-beta.12.
- Packages are not signed: the packed manifest lists every file's size and BLAKE3 hash, which a
  host checks for integrity (see `lapis-core`
  [`protocol/v1/lapis-extension-package.md`](https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.12/protocol/v1/lapis-extension-package.md)).
- The `lapis-p2p` daemon is downloaded from the `lapis-p2p` release `v0.1.0` and checked against
  `packaging/lapis-p2p/daemon.sha256` and the release's `SHA256SUMS`; staging fails on any mismatch.
  Its licence files in `packaging/lapis-p2p/` are vendored from `lapis-p2p` v0.1.0 (commit
  `654897a5`).
- The `package-check` workflow packs and verifies every packaged extension (`lapis-discord`, `lapis-meta-steam`, `lapis-p2p`, `lapis-p2p-friends`, `lapis-p2p-sync`, `lapis-remote-store`) on both platforms on every push
  and pull request. The repo variable `LAPIS_CORE_REF` selects the `lapis-core` ref used to build
  `lapis-extpack` (default `v0.1.0-beta.12`, the same tag the crates pin).

### Release flow

1. Bump the version in the extension's `Cargo.toml` and both of its
   `lapis-extension.*.json` templates (tests enforce they match).
2. Push the tag `lapis-discord-vX.Y.Z[-pre]`, `lapis-meta-steam-vX.Y.Z[-pre]`, `lapis-p2p-vX.Y.Z[-pre]`,
   `lapis-p2p-friends-vX.Y.Z[-pre]`,
   `lapis-p2p-sync-vX.Y.Z[-pre]` or `lapis-remote-store-vX.Y.Z[-pre]`; the version must
   equal the Cargo and template versions. The `release` workflow stages both platforms and calls
   the reusable workflow in `lapis-core`, which takes no secrets, runs in the `release`
   environment, and publishes a GitHub Release under the full tag with
   `lapis-extension-windows.zip`, `lapis-extension-linux.zip` and `SHA256SUMS`. To re-publish,
   run the workflow via `workflow_dispatch` from the tag ref.
3. The workflow passes `tag-prefix` (`lapis-discord-`, `lapis-meta-steam-`, `lapis-p2p-`, `lapis-p2p-friends-`, `lapis-p2p-sync-` or `lapis-remote-store-`) to the reusable
   workflow, which marks the release a prerelease only when the version after the prefix and an
   optional `v` contains a `-` (for example `0.5.0-beta.2`). This requires `lapis-core`
   v0.1.0-beta.12.

The Lapis launcher bundles pinned release zips of these extensions.

### Installing from a launcher

| Extension | `tagPrefix` |
| --- | --- |
| `lapis-discord` | `lapis-discord-` |
| `lapis-meta-steam` | `lapis-meta-steam-` |
| `lapis-p2p` | `lapis-p2p-` |
| `lapis-p2p-friends` | `lapis-p2p-friends-` |
| `lapis-p2p-sync` | `lapis-p2p-sync-` |

A `lapis-p2p-sync-v*` or `lapis-p2p-friends-v*` tag also starts with `lapis-p2p-`, but what follows
that prefix (`sync-v...`, `friends-v...`) is not semver, so a launcher looking for `lapis-p2p` skips it.

Leave `assetPattern` at its default (`lapis-extension-{platform}.zip`); each release holds one
extension. Without an explicit tag, `lapis-core` keeps releases whose tag starts with the prefix,
strips the prefix and an optional `v`, parses the rest as semver, and skips prereleases unless the
tag is named outright. See `lapis-core` `docs/extensions.md` and
`protocol/v1/lapis-extension-releases.md`.
