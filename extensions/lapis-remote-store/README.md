# lapis-remote-store

Cloud remote store for Lapis sync: op batches and content-addressed blobs on S3 (and
S3-compatible stores), Google Drive, OneDrive, Dropbox, WebDAV or a local folder, through
Apache OpenDAL 0.57, with client-side encryption (Argon2id, HKDF-SHA256, XChaCha20-Poly1305)
on by default.

## Status

Foundation (P5-ext-01a), library only. It is not a runnable or packaged extension: the sidecar
wire layer, the manifest and packaging come with P5-ext-01b, after core's Remote contract
(P4-core-06) is stamped.

Drive backends take their OAuth client from the host (`HostOauthClients`, a map keyed by provider; the
Lapis launcher ships Lapis's registered ids) or from the user's optional `backend.clientId`
override. No client id or secret is compiled into the extension.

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

## Tests

`cargo test -p lapis-remote-store` runs offline: the memory and fs backends, and localhost TCP
for the OAuth listener. The real-keychain test is ignored; run it with
`cargo test -p lapis-remote-store --test keychain -- --ignored`.

Reference: [docs/reference/lapis-remote-store/README.md](../../docs/reference/lapis-remote-store/README.md).
