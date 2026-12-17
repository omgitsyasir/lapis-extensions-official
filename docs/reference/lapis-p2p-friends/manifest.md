# `lapis-p2p-friends` manifest

`extensions/lapis-p2p-friends/lapis-extension.windows.json` and `lapis-extension.linux.json`
(schema version 2). They differ only in `platforms` and `entryPoints`; `version` equals the
crate's. `lapis-extpack` adds `files` with a BLAKE3 hash per file at pack time; packages are
unsigned ([lapis-extension-package.md][package]).

**Provisional against lapis-core v0.1.0-beta.11.** Beta.11 does not know the permission
`friends`: its `ExtensionManifest` refuses these templates, and `lapis-extpack` at beta.11 will
not pack them either. `tests/manifest.rs` pins the gap (`friends_permission_is_unknown_to_core_beta11`)
and checks everything else by reading the same templates with `friends` swapped for `library`.
There is no packaging or release wiring for this package (decision Q10/Q11); it arrives with the
core release that adds `friends` ([channel.md](channel.md), "Replace when real").

```json
{
  "schemaVersion": 2,
  "id": "lapis-p2p-friends",
  "version": "0.1.0-beta.1",
  "kind": "Service",
  "displayName": "Friends transport (lapis-p2p)",
  "provides": ["service:friends"],
  "permissions": ["network", "friends"],
  "platforms": ["windows"],
  "entryPoints": ["bin/lapis-p2p-friends.exe"],
  "configSchema": {"type": "object", "properties": {"daemon": {"type": "object", "properties": {"controlAddress": {"type": "string", "minLength": 1, "maxLength": 1024}}}}},
  "service": {"start": "open"}
}
```

(`configSchema` shortened: the template also has titles and a description.) `provides` is
`["service:friends"]`: core lists and starts a `Service` only when it provides a `service:<key>`
capability ([lapis-extension-package.md][package], section Service). There is no `service.events` (the sidecar listens to
no engine event, only to the lapis-p2p daemon) and no `gameSettingsSchema`.

### `Service`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `"kind": "Service"`

**Notes** A long-lived sidecar the engine starts with `LAPIS_EXTENSION_KIND=Service`; `service.start` is `open`, so it starts when the engine opens and stops at `shutdown`. The contract names no kind: Service is the planner's choice (decision Q1), kept in this file and `src/wire/handshake.rs` and asked of core. Its wire is in [methods.md](methods.md).

### `service:friends`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `"provides": ["service:friends"]`

**Notes** The capability that makes core list and start this `Service` ([package], section Service).

### `network`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `"permissions": ["network", "friends"]`

**Notes** The sidecar talks to the local lapis-p2p daemon over its control socket or named pipe, as `lapis-p2p-sync` does, and to nothing else; it mirrors that manifest (decision Q10).

### `friends`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `"permissions": ["network", "friends"]`

**Notes** The permission the contract adds for a friends transport: it lets the sidecar receive `friend.*` requests and send `friend.*` notifications. Unknown to lapis-core v0.1.0-beta.11, so the manifest is refused there until a release adds it.

### `bin/lapis-p2p-friends`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `"entryPoints": ["bin/lapis-p2p-friends.exe"]` (Windows), `["bin/lapis-p2p-friends"]` (Linux)

**Notes** The sidecar binary, built from `src/main.rs`. No staging script lists it yet.

### `daemon`

**Since** 0.1.0-beta.1

**Params** An object with `controlAddress` (string, 1 to 1024 characters): the lapis-p2p daemon's control socket (Unix) or named pipe (Windows), from its `daemon.json`.

**Result** n/a

**Errors** An address that is not a named pipe `\\.\pipe\...` (Windows) or not an absolute path (elsewhere), or has a NUL byte: the sidecar runs not configured ([`p2p.daemon-not-configured`](errors.md#p2pdaemon-not-configured)).

**Events** n/a

**Example** `{"daemon": {"controlAddress": "\\\\.\\pipe\\lapis-p2p-1"}}`

**Notes** The launcher sets it (`set_extension_config`); the file is read once at start, and core restarts a running sidecar when the config changes. Same key and shape as `lapis-p2p-sync`; read by `src/config.rs`, which a test checks against the schema.

[package]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.11/protocol/v1/lapis-extension-package.md
