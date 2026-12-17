# lapis-remote-store

Cloud remote store for Lapis sync: op batches and content-addressed blobs on S3 (and
S3-compatible stores), Google Drive, OneDrive, Dropbox, WebDAV or a local folder, through
Apache OpenDAL 0.57, with client-side encryption (Argon2id, HKDF-SHA256, XChaCha20-Poly1305)
on by default.

## Status

0.1.0-beta.2: a `Remote` extension for lapis-core v0.1.0-beta.11. The binary
`lapis-remote-store` is one long-lived sidecar for every instance of the extension and speaks
the Remote protocol v1 (JSON-RPC lines on stdin/stdout). Manifest templates:
`lapis-extension.windows.json` and `lapis-extension.linux.json`.

Drive backends take their OAuth client from the host (`HostOauthClients`, a map keyed by provider; the
Lapis launcher ships Lapis's registered ids) or from the user's optional `backend.clientId`
override (`clientId` in the instance config). No client id or secret is compiled into the extension.

## Modules

| Module | Purpose |
| :--- | :--- |
| `config` | `RemoteConfig`, `BackendConfig`, `EncryptionMode`, validation, id rules |
| `backend` | Builds the OpenDAL operator from config and secrets (no I/O) |
| `layout` | Object keys under `lapis/v1/` |
| `format` | The plaintext `format.json` and KDF bounds |
| `crypto` | Key derivation, object sealing, blob names |
| `cursor` | The opaque pull cursor |
| `secrets` | `SecretStore`: OS keychain and in-memory |
| `oauth` | Host-supplied OAuth clients, PKCE, authorization URLs, loopback listener, token exchange |
| `store` | `Store`: `init`, `unlock`, `lock`, `push_ops`, `pull_ops`, `has_blobs`, `put_blob`, `get_blob`, `status` |
| `error` | The `store.*` error codes |
| `wire` | The sidecar: framing, dispatch, instances, `remote.*` codes (`serve`, `Deps`) |

## Build and run

`cargo build -p lapis-remote-store` builds the sidecar; `just stage lapis-remote-store <platform>`
stages it and `just package lapis-remote-store <platform>` packs it (needs a `lapis-extpack` of
v0.1.0-beta.9 or later). Running it by hand: [development.md](../../docs/reference/development.md#running-the-remote-store-sidecar-by-hand).

## Tests

`cargo test -p lapis-remote-store` runs offline: the memory and fs backends, and localhost TCP
for the OAuth listener and a fake token endpoint. The wire tests replay core's sidecar fixtures
(`fixtures/core/sidecar/`) and drive the real binary over stdin/stdout. The real-keychain test is ignored; run it with
`cargo test -p lapis-remote-store --test keychain -- --ignored`.

Reference: [docs/reference/lapis-remote-store/README.md](../../docs/reference/lapis-remote-store/README.md)
(methods, errors and manifest next to it).
