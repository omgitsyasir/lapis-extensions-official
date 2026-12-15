# lapis-extensions-official

Official extensions for [Lapis](https://github.com/omgitsyasir/lapis-core).

- `extensions/lapis-meta-steam/`: Steam metadata and achievement schema provider.
- `extensions/lapis-p2p/`: peer-to-peer game transfer (sidecar plus the pinned `lapis-p2p` daemon).
- `extensions/lapis-remote-store/`: cloud remote store for sync (S3, Google Drive, OneDrive, Dropbox, WebDAV via OpenDAL; client-side encryption). Library foundation only: not packaged or released until the core Remote contract is stamped.
- `shared/`: reserved for shared Rust helper crates; currently empty.
- `fixtures/`: committed offline fixtures for deterministic tests (`steam/`, `p2p/`);
  `fixtures/mock_dumps/` is gitignored local raw dumps, not read by any test.
- `tools/docs-check/`: the `just docs-check` tool (not shipped).
- `docs/reference/`: reference for every public surface ([index](docs/reference/README.md),
  [development](docs/reference/development.md)).
- `packaging/`: staging scripts and the vendored daemon licence and hash pin.

Run `just verify` (format, clippy with `-D warnings`, tests; all offline).
`just docs-check` compares `docs/reference/` with the code (non-blocking until P2).

## Packaging and releases

The staged tree of extension `E` for platform `P` (`windows` or `linux`) is `target/staging/E/P`:

```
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
```

- `just stage <ext> <platform>` builds and stages that tree (host platform only).
- `just package <ext> <platform>` stages, then packs and verifies
  `dist/<ext>/lapis-extension-<platform>.zip` from `extensions/<ext>/lapis-extension.<platform>.json`.
  It needs `LAPIS_SIGNING_KEY` and either `LAPIS_EXTPACK` (path to a `lapis-extpack` binary) or
  `lapis-extpack` on `PATH`. Build the tool with `cargo build --release -p lapis-extpack` in
  `lapis-core`, and generate a key with `lapis-extpack keygen --out <private dir>/publisher.key`.
  Keep that key outside this repo. Set `LAPIS_PUBLISHER_KEY` to also pin the publisher on verify.
- The `lapis-p2p` daemon is downloaded from the `lapis-p2p` release `v0.1.0` and checked against
  `packaging/lapis-p2p/daemon.sha256` and the release's `SHA256SUMS`; staging fails on any mismatch.
  Its licence files in `packaging/lapis-p2p/` are vendored from `lapis-p2p` v0.1.0 (commit
  `654897a5`).
- The `package-check` workflow packs and verifies both extensions on both platforms on every push
  and pull request with an ephemeral key that is never kept. The repo variable `LAPIS_CORE_REF`
  selects the `lapis-core` ref used to build `lapis-extpack` (default `v0.1.0-beta.5`, the same tag the crates pin).

### Release flow

1. A maintainer creates the `release` environment with the secret `LAPIS_SIGNING_KEY`, and
   optionally the repo variable `LAPIS_PUBLISHER_KEY`.
2. Bump the version in the extension's `Cargo.toml` and both of its
   `lapis-extension.*.json` templates (tests enforce they match).
3. Push the tag `lapis-meta-steam-vX.Y.Z` or `lapis-p2p-vX.Y.Z`; the version must equal the
   Cargo and template versions. The `release` workflow stages both platforms and calls the
   reusable workflow in `lapis-core`, which publishes a GitHub Release under the full tag with
   `lapis-extension-windows.zip`, `lapis-extension-linux.zip` and `SHA256SUMS`. To re-publish,
   run the workflow via `workflow_dispatch` from the tag ref.
4. The workflow passes `tag-prefix` (`lapis-meta-steam-` or `lapis-p2p-`) to the reusable
   workflow, which marks the release a prerelease only when the version after the prefix and an
   optional `v` contains a `-`. This requires `lapis-core` v0.1.0-beta.5, which must exist
   before the first release tag is pushed.

### Installing from a launcher

| Extension | `tagPrefix` |
| --- | --- |
| `lapis-meta-steam` | `lapis-meta-steam-` |
| `lapis-p2p` | `lapis-p2p-` |

Leave `assetPattern` at its default (`lapis-extension-{platform}.zip`); each release holds one
extension. Without an explicit tag, `lapis-core` keeps releases whose tag starts with the prefix,
strips the prefix and an optional `v`, parses the rest as semver, and skips prereleases unless the
tag is named outright. See `lapis-core` `docs/extensions.md` and
`protocol/v1/lapis-extension-releases.md`.
