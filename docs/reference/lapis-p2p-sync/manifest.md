# `lapis-p2p-sync` manifest

`lapis-extension.windows.json` and `lapis-extension.linux.json` (schema version 2; a version 1
manifest cannot declare `kind: Remote` or `configSchema`). `lapis-extpack` adds `files` with a
BLAKE3 hash per file at pack time; packages are unsigned ([lapis-extension-package.md][package]).
`tests/manifest.rs` reads both templates with lapis-core's own `ExtensionManifest` at the
pinned tag.

```json
{
  "schemaVersion": 2,
  "id": "lapis-p2p-sync",
  "version": "0.1.1-beta.1",
  "kind": "Remote",
  "displayName": "My devices sync (lapis-p2p)",
  "provides": ["remote:p2p-group"],
  "permissions": ["network"],
  "platforms": ["windows"],
  "entryPoints": ["bin/lapis-p2p-sync.exe"],
  "configSchema": {"type": "object", "properties": {"daemon": {"type": "object", "properties": {"controlAddress": {"type": "string", "minLength": 1, "maxLength": 1024}}}}},
  "remote": {"protocol": 1, "encryption": "endToEnd", "instanceSchema": {"type": "object", "properties": {}}, "maxInstances": 1, "maxBlobBytes": 268435456}
}
```

(`configSchema` shortened: the template also has titles and a description.)

### `Remote`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `"kind": "Remote"`

**Notes** A long-lived sidecar started once with `LAPIS_EXTENSION_KIND=Remote` ([lapis-sync.md section 6][sync]).

### `remote:p2p-group`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `"provides": ["remote:p2p-group"]`

**Notes** The user's own devices as one remote, over the lapis-p2p daemon.

### `network`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `"permissions": ["network"]`

**Notes** Talks to the local daemon's control socket; the daemon does the networking.

### `bin/lapis-p2p-sync`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `"entryPoints": ["bin/lapis-p2p-sync.exe"]` (Windows), `["bin/lapis-p2p-sync"]` (Linux)

**Notes** The only entry point; the binary of this crate.

## Config

### `daemon`

**Since** 0.1.0-beta.1

**Params** `{controlAddress}`: the daemon's control address from its `daemon.json`: a named pipe `\\.\pipe\...` on Windows, an absolute socket path on Unix; 1 to 1024 bytes.

**Result** n/a

**Errors** Unset, invalid or unreadable: every data call fails with [`remote.daemon-not-configured`](errors.md#remotedaemon-not-configured) and `status` is `error` with `action` `editConfig`.

**Events** n/a

**Example** `{"daemon": {"controlAddress": "\\\\.\\pipe\\lapis-p2p-1"}}`

**Notes** The launcher, which supervises the daemon, sets it with `set_extension_config`. Read once at start from `LAPIS_EXTENSION_CONFIG` (at most 64 KiB). Core restarts a running sidecar when the extension config changes (`shutdown`, then `initialize` and every `configure`; lapis-sync.md 6.2), so a changed address applies at once.

## The remote section

- `protocol` 1.
- `encryption` `endToEnd` (lapis-sync.md [6.1][manifest-encryption]): the promise that every
  instance encrypts before anything leaves the device. Here the daemon's device-to-device
  connections are encrypted between the two devices (a relay sees only ciphertext), and only
  the user's own `full` and `admin` devices can read the share
  ([Trust boundary](README.md#trust-boundary)). Because of it core also pushes the private
  datasets (`identity` in core 0.1.0-beta.11) to the instance, without
  `syncPrivateDatasets` ([6.8][private]). It is not encryption at rest: the share, the
  inboxes and the other files of the [data folder](README.md#data-folder) are plaintext on
  each device.
- `instanceSchema` is an empty object schema: an instance has nothing to configure, so there
  are no instance-config surfaces.
- `maxInstances` 1: one device group per daemon identity. Core enforces it in `add_remote`.
- `maxBlobBytes` 268435456 (256 MiB), the library's blob limit.
- No `datasets`: every selectable dataset. Private datasets must not be listed (core refuses
  the manifest); they come with `encryption`.

[sync]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.11/protocol/v1/lapis-sync.md#6-remote-sidecar-protocol-p4-core-06
[manifest-encryption]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.11/protocol/v1/lapis-sync.md#61-manifest
[private]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.11/protocol/v1/lapis-sync.md#68-private-datasets
[package]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.11/protocol/v1/lapis-extension-package.md
