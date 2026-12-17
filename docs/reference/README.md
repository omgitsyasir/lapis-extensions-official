# Reference

Reference for every public surface of this repo: the methods, notifications, error codes,
manifest fields, settings, environment variables and data folders of each extension, and the
lapis-p2p daemon calls the `lapis-p2p` sidecar and device-group library depend on.
`lapis-remote-store` and `lapis-p2p-sync` are `Remote` extensions (long-lived sidecars, since
their 0.1.0-beta.1);
`lapis-discord` is a `Service` package (0.1.0-beta.4, needs a core 0.1.0-beta.11 host) on the stamped P8 contract, tested
against core's Service fixtures. `lapis-p2p-friends` is a `Service` package (0.1.0-beta.1, needs a core 0.1.0-beta.12
host), tested against core's friends fixtures and an in-process fake network. Building, testing and the pinned
`lapis-core` are in [development.md](development.md).

Cross-repo protocols are linked, never copied. They live in `lapis-core` at the pinned tag
`v0.1.0-beta.12`:

- [lapis-extension-sidecar.md][sidecar]: process model, framing, `acquire`, `describe`,
  `search`, `discover`, `version`, `cancel`, notifications, and the codes the host produces.
- [lapis-describe.schema.json][describe-schema]: the result of `describe`.
- [lapis-extension.schema.json][manifest-schema] (schema v2) and
  [lapis-extension-package.md][package]: the manifest, package layout and integrity (per-file
  BLAKE3; no signatures).
- [lapis-extension-releases.md][releases]: release assets and how a launcher finds them.
- [lapis-tree-v1.md][tree]: the tree hash an `acquire` result names.
- [lapis-sync.md][sync] section 6: the `Remote` sidecar protocol `lapis-remote-store` and
  `lapis-p2p-sync` speak (long-lived process, `initialize`, `configure`, ops and blobs, `remote.*` codes).

## Doc standard

Every surface has one entry in the template of ROADMAP section 3:
Name · Since · Params · Result · Errors · Events · Example · Notes.

- An entry is a level-3 heading whose whole text is one backticked token, for example
  `` ### `describe` ``. The heading is the Name. Prose uses any other heading (another level,
  or a `###` with more text).
- The entry's block (until the next level 1 to 3 heading) holds the seven labels in bold:
  `**Since**`, `**Params**`, `**Result**`, `**Errors**`, `**Events**`, `**Example**`,
  `**Notes**`.
- `n/a` marks a field that does not apply; `TODO` one that cannot yet be stated truthfully.
- Since is the extension version that introduced the surface, from the version bump commits
  (`git log -S`).
- Per-extension entries live in `docs/reference/<extension folder>/*.md`; every surface token
  also appears, backticked, in the index below.

## `just docs-check`

`tools/docs-check` (a workspace binary, not shipped) reads the surface from the code and compares
it with these docs. It is offline and has no dependency besides `serde_json`.

What it extracts per extension (`tools/docs-check/src/extract.rs`); test code (`*tests.rs`
files and everything after `#[cfg(test)]`) and comment lines are skipped:

| Category | Source |
| :--- | :--- |
| `method` | the `METHODS` const in `src/wire.rs` (a missing or empty `METHODS` is an error, except in a library crate: no `src/wire.rs` and no `lapis-extension.*.json`, which has no method, notification or wire rpc-code surfaces) |
| `notification-in` | `cancel`, when `src/main.rs` has the literal `"cancel"`, and the names in the `NOTIFICATIONS_IN` const of `src/wire.rs` (long-lived sidecars) |
| `notification-out` | every `notify("X"` in `src/wire.rs` |
| `rpc-code` | `const NAME: i64 = N;` in `src/wire.rs` and `src/error.rs`, for N from -32768 to -32000 |
| `error-code` | string literals shaped like `ns.name-part` in `src/error.rs` and any nested `src/**/error.rs` |
| `daemon-rpc` | string literals shaped like `v1.name` in `src/**/*.rs` |
| `env` | `var("X")` and `var_os("X")` in `src/**/*.rs` |
| `config` | the top-level `properties` of a manifest template's `configSchema`, or of `config.schema.json` if present |
| `game-setting` | the top-level `properties` of a manifest template's `gameSettingsSchema`, or of `game-settings.schema.json` if present |
| `instance-config` | the top-level `properties` of a manifest template's `remote.instanceSchema` (`Remote` extensions) |
| `kind`, `capability`, `permission`, `entry-point` | `kind`, `provides`, `permissions` and `entryPoints` (without `.exe`) of every `lapis-extension.*.json` |
| `service-event` | the names in `service.events` of every `lapis-extension.*.json` (`Service` extensions) |

What it reports, one line each, then `docs-check: <n> surfaces, <m> problems`:

- `missing`: a surface without an entry.
- `stale`: an entry whose token is not a surface of that extension.
- `duplicate`: a token with two entries in one extension.
- `incomplete`: an entry that lacks some of the seven labels.
- `unindexed`: a surface token that does not appear, backticked, in this file.
- `missing docs/reference/README.md`: this file is absent.

Exit status 0 is clean, 1 means problems, 2 means the code or docs could not be read (for
example, no `METHODS` const, or a manifest without `src/wire.rs`). `cargo run -q -p docs-check -- --list` prints every extracted
surface (extension, category, token, source file) without checking the docs;
`--root <path>` checks another checkout.

`just docs-check` is non-blocking until P2: it is not part of `just verify`, and CI runs it in
the `verify` workflow with `continue-on-error: true`. At P2 it becomes blocking.

## Index

### lapis-discord (81 surfaces)

| Category | Surface | Doc |
| :--- | :--- | :--- |
| method | `initialize` | [methods.md](lapis-discord/methods.md#initialize) |
| method | `status` | [methods.md](lapis-discord/methods.md#status) |
| notification-in | `shutdown` | [methods.md](lapis-discord/methods.md#shutdown) |
| notification-in | `$/cancel` | [methods.md](lapis-discord/methods.md#cancel) |
| notification-in | `hostParamsChanged` | [methods.md](lapis-discord/methods.md#hostparamschanged) |
| notification-in | `event` | [methods.md](lapis-discord/methods.md#event) |
| notification-out | `statusChanged` | [methods.md](lapis-discord/methods.md#statuschanged) |
| rpc-code | `-32000` | [errors.md](lapis-discord/errors.md#-32000) |
| rpc-code | `-32601` | [errors.md](lapis-discord/errors.md#-32601) |
| env | `LAPIS_EXTENSION_CONFIG` | [README.md](lapis-discord/README.md#lapis_extension_config) |
| env | `LAPIS_EXTENSION_KIND` | [README.md](lapis-discord/README.md#lapis_extension_kind) |
| env | `DISPLAY` | [README.md](lapis-discord/README.md#display) |
| error-code | `discord.not-running` | [errors.md](lapis-discord/errors.md#discordnot-running) |
| error-code | `discord.handshake` | [errors.md](lapis-discord/errors.md#discordhandshake) |
| error-code | `discord.protocol` | [errors.md](lapis-discord/errors.md#discordprotocol) |
| error-code | `discord.closed` | [errors.md](lapis-discord/errors.md#discordclosed) |
| error-code | `discord.rejected` | [errors.md](lapis-discord/errors.md#discordrejected) |
| error-code | `discord.invalid-setting` | [errors.md](lapis-discord/errors.md#discordinvalid-setting) |
| error-code | `discord.application-id-missing` | [errors.md](lapis-discord/errors.md#discordapplication-id-missing) |
| error-code | `discord.io` | [errors.md](lapis-discord/errors.md#discordio) |
| error-code | `discord.library-missing` | [errors.md](lapis-discord/errors.md#discordlibrary-missing) |
| config | `enabled` | [settings.md](lapis-discord/settings.md#enabled) |
| config | `privacy` | [settings.md](lapis-discord/settings.md#privacy) |
| config | `rules` | [settings.md](lapis-discord/settings.md#rules) |
| config | `hideAdult` | [settings.md](lapis-discord/settings.md#hideadult) |
| config | `hideUnfocused` | [settings.md](lapis-discord/settings.md#hideunfocused) |
| config | `idleHideMinutes` | [settings.md](lapis-discord/settings.md#idlehideminutes) |
| config | `party` | [settings.md](lapis-discord/settings.md#party) |
| config | `timer` | [settings.md](lapis-discord/settings.md#timer) |
| config | `name` | [settings.md](lapis-discord/settings.md#name) |
| config | `browsing` | [settings.md](lapis-discord/settings.md#browsing) |
| config | `memberList` | [settings-card.md](lapis-discord/settings-card.md#memberlist) |
| config | `line1` | [settings-card.md](lapis-discord/settings-card.md#line1) |
| config | `line2` | [settings-card.md](lapis-discord/settings-card.md#line2) |
| config | `steamFields` | [settings-card.md](lapis-discord/settings-card.md#steamfields) |
| config | `steamKeys` | [settings-card.md](lapis-discord/settings-card.md#steamkeys) |
| config | `unresolved` | [settings-card.md](lapis-discord/settings-card.md#unresolved) |
| config | `fallbackText` | [settings-card.md](lapis-discord/settings-card.md#fallbacktext) |
| config | `achievementFlashSeconds` | [settings-card.md](lapis-discord/settings-card.md#achievementflashseconds) |
| config | `largeImage` | [settings-card.md](lapis-discord/settings-card.md#largeimage) |
| config | `largeImageText` | [settings-card.md](lapis-discord/settings-card.md#largeimagetext) |
| config | `smallImage` | [settings-card.md](lapis-discord/settings-card.md#smallimage) |
| config | `smallImageText` | [settings-card.md](lapis-discord/settings-card.md#smallimagetext) |
| config | `clickable` | [settings-card.md](lapis-discord/settings-card.md#clickable) |
| config | `buttons` | [settings-card.md](lapis-discord/settings-card.md#buttons) |
| game-setting | `applicationId` | [settings.md](lapis-discord/settings.md#applicationid) |
| kind | `Service` | [manifest.md](lapis-discord/manifest.md#service) |
| capability | `service:discord` | [manifest.md](lapis-discord/manifest.md#servicediscord) |
| permission | `library` | [manifest.md](lapis-discord/manifest.md#library) |
| entry-point | `bin/lapis-discord` | [manifest.md](lapis-discord/manifest.md#binlapis-discord) |
| service-event | `runStarted` | [manifest.md](lapis-discord/manifest.md#runstarted) |
| service-event | `runEnded` | [manifest.md](lapis-discord/manifest.md#runended) |
| service-event | `runPidsChanged` | [manifest.md](lapis-discord/manifest.md#runpidschanged) |
| service-event | `runAttributesChanged` | [manifest.md](lapis-discord/manifest.md#runattributeschanged) |
| service-event | `richPresence` | [manifest.md](lapis-discord/manifest.md#richpresence) |
| service-event | `achievementUnlocked` | [manifest.md](lapis-discord/manifest.md#achievementunlocked) |
| service-event | `gameChanged` | [manifest.md](lapis-discord/manifest.md#gamechanged) |
| service-event | `gameExtensionSettingsChanged` | [manifest.md](lapis-discord/manifest.md#gameextensionsettingschanged) |

Overview, process, focus and idle, templates, privacy and the IPC client: [lapis-discord/README.md](lapis-discord/README.md).
The wire (methods, notifications, engine requests, which run is shown): [lapis-discord/methods.md](lapis-discord/methods.md).
The stored settings (config and per-game keys): [lapis-discord/settings.md](lapis-discord/settings.md).
The manifests (kind, capability, permission, entry point, `service.events`): [lapis-discord/manifest.md](lapis-discord/manifest.md).
The `game-setting` keys other than `applicationId` are the config keys (without `browsing`)
and share their entries.

### lapis-meta-steam (24 surfaces)

| Category | Surface | Doc |
| :--- | :--- | :--- |
| method | `describe` | [methods.md](lapis-meta-steam/methods.md#describe) |
| method | `search` | [methods.md](lapis-meta-steam/methods.md#search) |
| method | `discover` | [methods.md](lapis-meta-steam/methods.md#discover) |
| method | `presenceText` | [methods.md](lapis-meta-steam/methods.md#presencetext) |
| notification-in | `cancel` | [methods.md](lapis-meta-steam/methods.md#cancel) |
| rpc-code | `-32700` | [errors.md](lapis-meta-steam/errors.md#-32700) |
| rpc-code | `-32601` | [errors.md](lapis-meta-steam/errors.md#-32601) |
| rpc-code | `-32602` | [errors.md](lapis-meta-steam/errors.md#-32602) |
| rpc-code | `-32000` | [errors.md](lapis-meta-steam/errors.md#-32000) |
| error-code | `steam.bad-request` | [errors.md](lapis-meta-steam/errors.md#steambad-request) |
| error-code | `steam.unsupported-game` | [errors.md](lapis-meta-steam/errors.md#steamunsupported-game) |
| error-code | `steam.not-found` | [errors.md](lapis-meta-steam/errors.md#steamnot-found) |
| error-code | `steam.rate-limited` | [errors.md](lapis-meta-steam/errors.md#steamrate-limited) |
| error-code | `steam.unavailable` | [errors.md](lapis-meta-steam/errors.md#steamunavailable) |
| error-code | `steam.bad-response` | [errors.md](lapis-meta-steam/errors.md#steambad-response) |
| error-code | `steam.achievements-unavailable` | [errors.md](lapis-meta-steam/errors.md#steamachievements-unavailable) |
| env | `LAPIS_EXTENSION_SECRETS` | [README.md](lapis-meta-steam/README.md#lapis_extension_secrets) |
| env | `LAPIS_EXTENSION_CONFIG` | [README.md](lapis-meta-steam/README.md#lapis_extension_config) |
| config | `webApiKey` | [manifest.md](lapis-meta-steam/manifest.md#webapikey) |
| config | `saveHints` | [manifest.md](lapis-meta-steam/manifest.md#savehints) |
| kind | `MetadataProvider` | [manifest.md](lapis-meta-steam/manifest.md#metadataprovider) |
| capability | `metadata:steam` | [manifest.md](lapis-meta-steam/manifest.md#metadatasteam) |
| permission | `network` | [manifest.md](lapis-meta-steam/manifest.md#network) |
| entry-point | `bin/lapis-meta-steam` | [manifest.md](lapis-meta-steam/manifest.md#binlapis-meta-steam) |

Overview, data folders and environment: [lapis-meta-steam/README.md](lapis-meta-steam/README.md).

### lapis-p2p (53 surfaces)

| Category | Surface | Doc |
| :--- | :--- | :--- |
| method | `acquire` | [methods.md](lapis-p2p/methods.md#acquire) |
| notification-in | `cancel` | [methods.md](lapis-p2p/methods.md#cancel) |
| notification-out | `progress` | [methods.md](lapis-p2p/methods.md#progress) |
| notification-out | `log` | [methods.md](lapis-p2p/methods.md#log) |
| notification-out | `driverState` | [methods.md](lapis-p2p/methods.md#driverstate) |
| rpc-code | `-32000` | [errors.md](lapis-p2p/errors.md#-32000) |
| error-code | `p2p.bad-request` | [errors.md](lapis-p2p/errors.md#p2pbad-request) |
| error-code | `p2p.no-offer` | [errors.md](lapis-p2p/errors.md#p2pno-offer) |
| error-code | `p2p.bad-offer` | [errors.md](lapis-p2p/errors.md#p2pbad-offer) |
| error-code | `p2p.daemon-unavailable` | [errors.md](lapis-p2p/errors.md#p2pdaemon-unavailable) |
| error-code | `p2p.share-unavailable` | [errors.md](lapis-p2p/errors.md#p2pshare-unavailable) |
| error-code | `p2p.source-changed` | [errors.md](lapis-p2p/errors.md#p2psource-changed) |
| error-code | `p2p.cancelled-by-peer` | [errors.md](lapis-p2p/errors.md#p2pcancelled-by-peer) |
| error-code | `p2p.disk` | [errors.md](lapis-p2p/errors.md#p2pdisk) |
| error-code | `p2p.transfer-failed` | [errors.md](lapis-p2p/errors.md#p2ptransfer-failed) |
| error-code | `p2p.cancelled` | [errors.md](lapis-p2p/errors.md#p2pcancelled) |
| error-code | `p2p.peer-offline` | [errors.md](lapis-p2p/errors.md#p2ppeer-offline) |
| error-code | `p2p.overlay-present` | [errors.md](lapis-p2p/errors.md#p2poverlay-present) |
| daemon-rpc | `v1.status` | [daemon.md](lapis-p2p/daemon.md#v1status) |
| daemon-rpc | `v1.events.subscribe` | [daemon.md](lapis-p2p/daemon.md#v1eventssubscribe) |
| daemon-rpc | `v1.transfer.list` | [daemon.md](lapis-p2p/daemon.md#v1transferlist) |
| daemon-rpc | `v1.transfer.pull` | [daemon.md](lapis-p2p/daemon.md#v1transferpull) |
| daemon-rpc | `v1.transfer.cancel` | [daemon.md](lapis-p2p/daemon.md#v1transfercancel) |
| daemon-rpc | `v1.event` | [daemon.md](lapis-p2p/daemon.md#v1event) |
| daemon-rpc | `v1.peers.list` | [daemon.md](lapis-p2p/daemon.md#v1peerslist) |
| daemon-rpc | `v1.config.get` | [daemon.md](lapis-p2p/daemon.md#v1configget) |
| daemon-rpc | `v1.config.set` | [daemon.md](lapis-p2p/daemon.md#v1configset) |
| daemon-rpc | `v1.config.unset` | [daemon.md](lapis-p2p/daemon.md#v1configunset) |
| daemon-rpc | `v1.transfer.send` | [daemon.md](lapis-p2p/daemon.md#v1transfersend) |
| error-code | `group.bad-request` | [group.md](lapis-p2p/group.md#groupbad-request) |
| error-code | `group.daemon-unavailable` | [group.md](lapis-p2p/group.md#groupdaemon-unavailable) |
| error-code | `group.daemon-error` | [group.md](lapis-p2p/group.md#groupdaemon-error) |
| error-code | `group.peer-offline` | [group.md](lapis-p2p/group.md#grouppeer-offline) |
| error-code | `group.pending` | [group.md](lapis-p2p/group.md#grouppending) |
| error-code | `group.not-found` | [group.md](lapis-p2p/group.md#groupnot-found) |
| error-code | `group.integrity` | [group.md](lapis-p2p/group.md#groupintegrity) |
| error-code | `group.too-large` | [group.md](lapis-p2p/group.md#grouptoo-large) |
| error-code | `group.config` | [group.md](lapis-p2p/group.md#groupconfig) |
| error-code | `group.io` | [group.md](lapis-p2p/group.md#groupio) |
| env | `LAPIS_EXTENSION_DATA_DIR` | [README.md](lapis-p2p/README.md#lapis_extension_data_dir) |
| kind | `Acquisition` | [manifest.md](lapis-p2p/manifest.md#acquisition) |
| capability | `acquisition:p2p` | [manifest.md](lapis-p2p/manifest.md#acquisitionp2p) |
| permission | `network` | [manifest.md](lapis-p2p/manifest.md#network) |
| entry-point | `bin/lapis-p2p-acquire` | [manifest.md](lapis-p2p/manifest.md#binlapis-p2p-acquire) |
| entry-point | `bin/lapis-p2p` | [manifest.md](lapis-p2p/manifest.md#binlapis-p2p) |

Overview, data folders and environment: [lapis-p2p/README.md](lapis-p2p/README.md).
Device-group design: [lapis-p2p/group.md](lapis-p2p/group.md).

### lapis-p2p-friends (41 surfaces)

| Category | Surface | Doc |
| :--- | :--- | :--- |
| method | `friend.forgetPeer` | [methods.md](lapis-p2p-friends/methods.md#friendforgetpeer) |
| method | `friend.pairAccept` | [methods.md](lapis-p2p-friends/methods.md#friendpairaccept) |
| method | `friend.pairStart` | [methods.md](lapis-p2p-friends/methods.md#friendpairstart) |
| method | `friend.send` | [methods.md](lapis-p2p-friends/methods.md#friendsend) |
| method | `initialize` | [methods.md](lapis-p2p-friends/methods.md#initialize) |
| method | `status` | [methods.md](lapis-p2p-friends/methods.md#status) |
| notification-in | `$/cancel` | [methods.md](lapis-p2p-friends/methods.md#cancel) |
| notification-in | `hostParamsChanged` | [methods.md](lapis-p2p-friends/methods.md#hostparamschanged) |
| notification-in | `shutdown` | [methods.md](lapis-p2p-friends/methods.md#shutdown) |
| notification-out | `friend.peerSeen` | [methods.md](lapis-p2p-friends/methods.md#friendpeerseen) |
| notification-out | `friend.received` | [methods.md](lapis-p2p-friends/methods.md#friendreceived) |
| notification-out | `friend.transportIds` | [methods.md](lapis-p2p-friends/methods.md#friendtransportids) |
| notification-out | `statusChanged` | [methods.md](lapis-p2p-friends/methods.md#statuschanged) |
| rpc-code | `-32000` | [errors.md](lapis-p2p-friends/errors.md#-32000) |
| rpc-code | `-32600` | [errors.md](lapis-p2p-friends/errors.md#-32600) |
| rpc-code | `-32601` | [errors.md](lapis-p2p-friends/errors.md#-32601) |
| rpc-code | `-32602` | [errors.md](lapis-p2p-friends/errors.md#-32602) |
| env | `LAPIS_EXTENSION_CONFIG` | [README.md](lapis-p2p-friends/README.md#lapis_extension_config) |
| env | `LAPIS_EXTENSION_KIND` | [README.md](lapis-p2p-friends/README.md#lapis_extension_kind) |
| error-code | `friends.bad-request` | [errors.md](lapis-p2p-friends/errors.md#friendsbad-request) |
| error-code | `friends.busy` | [errors.md](lapis-p2p-friends/errors.md#friendsbusy) |
| error-code | `friends.pair-failed` | [errors.md](lapis-p2p-friends/errors.md#friendspair-failed) |
| error-code | `friends.pair-rejected` | [errors.md](lapis-p2p-friends/errors.md#friendspair-rejected) |
| error-code | `friends.too-large` | [errors.md](lapis-p2p-friends/errors.md#friendstoo-large) |
| error-code | `friends.unavailable` | [errors.md](lapis-p2p-friends/errors.md#friendsunavailable) |
| error-code | `p2p.app-messages-missing` | [errors.md](lapis-p2p-friends/errors.md#p2papp-messages-missing) |
| error-code | `p2p.app-messages-unsupported-client` | [errors.md](lapis-p2p-friends/errors.md#p2papp-messages-unsupported-client) |
| error-code | `p2p.daemon-not-configured` | [errors.md](lapis-p2p-friends/errors.md#p2pdaemon-not-configured) |
| error-code | `p2p.daemon-unavailable` | [errors.md](lapis-p2p-friends/errors.md#p2pdaemon-unavailable) |
| error-code | `p2p.topics-failed` | [errors.md](lapis-p2p-friends/errors.md#p2ptopics-failed) |
| daemon-rpc | `v1.capabilities` | [daemon.md](lapis-p2p-friends/daemon.md#v1capabilities) |
| daemon-rpc | `v1.config.get` | [daemon.md](lapis-p2p-friends/daemon.md#v1configget) |
| daemon-rpc | `v1.pair.accept` | [daemon.md](lapis-p2p-friends/daemon.md#v1pairaccept) |
| daemon-rpc | `v1.pair.cancel` | [daemon.md](lapis-p2p-friends/daemon.md#v1paircancel) |
| daemon-rpc | `v1.app.topics.set` | [daemon.md](lapis-p2p-friends/daemon.md#v1apptopicsset) |
| daemon-rpc | `v1.app.topics.remove` | [daemon.md](lapis-p2p-friends/daemon.md#v1apptopicsremove) |
| daemon-rpc | `v1.app.send` | [daemon.md](lapis-p2p-friends/daemon.md#v1appsend) |
| daemon-rpc | `v1.pair.start` | [daemon.md](lapis-p2p-friends/daemon.md#v1pairstart) |
| daemon-rpc | `v1.peers.list` | [daemon.md](lapis-p2p-friends/daemon.md#v1peerslist) |
| daemon-rpc | `v1.peers.remove` | [daemon.md](lapis-p2p-friends/daemon.md#v1peersremove) |
| config | `daemon` | [manifest.md](lapis-p2p-friends/manifest.md#daemon) |
| kind | `Service` | [manifest.md](lapis-p2p-friends/manifest.md#service) |
| capability | `service:friends` | [manifest.md](lapis-p2p-friends/manifest.md#servicefriends) |
| permission | `friends` | [manifest.md](lapis-p2p-friends/manifest.md#friends) |
| permission | `network` | [manifest.md](lapis-p2p-friends/manifest.md#network) |
| entry-point | `bin/lapis-p2p-friends` | [manifest.md](lapis-p2p-friends/manifest.md#binlapis-p2p-friends) |

Overview, the channel seam and contract constants: [lapis-p2p-friends/README.md](lapis-p2p-friends/README.md); the wire is in [methods.md](lapis-p2p-friends/methods.md) and the manifest (kind, capability, permissions, entry point) in [manifest.md](lapis-p2p-friends/manifest.md).

### lapis-p2p-sync (40 surfaces)

| Category | Surface | Doc |
| :--- | :--- | :--- |
| method | `configure` | [methods.md](lapis-p2p-sync/methods.md#configure) |
| method | `forget` | [methods.md](lapis-p2p-sync/methods.md#forget) |
| method | `getBlob` | [methods.md](lapis-p2p-sync/methods.md#getblob) |
| method | `hasBlobs` | [methods.md](lapis-p2p-sync/methods.md#hasblobs) |
| method | `initialize` | [methods.md](lapis-p2p-sync/methods.md#initialize) |
| method | `pullOps` | [methods.md](lapis-p2p-sync/methods.md#pullops) |
| method | `pushOps` | [methods.md](lapis-p2p-sync/methods.md#pushops) |
| method | `putBlob` | [methods.md](lapis-p2p-sync/methods.md#putblob) |
| method | `status` | [methods.md](lapis-p2p-sync/methods.md#status) |
| method | `test` | [methods.md](lapis-p2p-sync/methods.md#test) |
| method | `x.members` | [methods.md](lapis-p2p-sync/methods.md#xmembers) |
| notification-in | `$/cancel` | [methods.md](lapis-p2p-sync/methods.md#cancel) |
| notification-in | `hostParamsChanged` | [methods.md](lapis-p2p-sync/methods.md#hostparamschanged) |
| notification-in | `shutdown` | [methods.md](lapis-p2p-sync/methods.md#shutdown) |
| notification-out | `log` | [methods.md](lapis-p2p-sync/methods.md#log) |
| notification-out | `progress` | [methods.md](lapis-p2p-sync/methods.md#progress) |
| notification-out | `remoteChanged` | [methods.md](lapis-p2p-sync/methods.md#remotechanged) |
| notification-out | `statusChanged` | [methods.md](lapis-p2p-sync/methods.md#statuschanged) |
| rpc-code | `-32000` | [errors.md](lapis-p2p-sync/errors.md#-32000) |
| rpc-code | `-32601` | [errors.md](lapis-p2p-sync/errors.md#-32601) |
| rpc-code | `-32602` | [errors.md](lapis-p2p-sync/errors.md#-32602) |
| error-code | `remote.bad-request` | [errors.md](lapis-p2p-sync/errors.md#remotebad-request) |
| error-code | `remote.blob-not-found` | [errors.md](lapis-p2p-sync/errors.md#remoteblob-not-found) |
| error-code | `remote.blob-unavailable` | [errors.md](lapis-p2p-sync/errors.md#remoteblob-unavailable) |
| error-code | `remote.cursor-expired` | [errors.md](lapis-p2p-sync/errors.md#remotecursor-expired) |
| error-code | `remote.daemon-not-configured` | [errors.md](lapis-p2p-sync/errors.md#remotedaemon-not-configured) |
| error-code | `remote.failed` | [errors.md](lapis-p2p-sync/errors.md#remotefailed) |
| error-code | `remote.integrity` | [errors.md](lapis-p2p-sync/errors.md#remoteintegrity) |
| error-code | `remote.io` | [errors.md](lapis-p2p-sync/errors.md#remoteio) |
| error-code | `remote.offline` | [errors.md](lapis-p2p-sync/errors.md#remoteoffline) |
| error-code | `remote.too-large` | [errors.md](lapis-p2p-sync/errors.md#remotetoo-large) |
| error-code | `remote.unknown-instance` | [errors.md](lapis-p2p-sync/errors.md#remoteunknown-instance) |
| env | `LAPIS_EXTENSION_CONFIG` | [README.md](lapis-p2p-sync/README.md#lapis_extension_config) |
| env | `LAPIS_EXTENSION_DATA_DIR` | [README.md](lapis-p2p-sync/README.md#lapis_extension_data_dir) |
| env | `LAPIS_EXTENSION_KIND` | [README.md](lapis-p2p-sync/README.md#lapis_extension_kind) |
| kind | `Remote` | [manifest.md](lapis-p2p-sync/manifest.md#remote) |
| capability | `remote:p2p-group` | [manifest.md](lapis-p2p-sync/manifest.md#remotep2p-group) |
| permission | `network` | [manifest.md](lapis-p2p-sync/manifest.md#network) |
| entry-point | `bin/lapis-p2p-sync` | [manifest.md](lapis-p2p-sync/manifest.md#binlapis-p2p-sync) |
| config | `daemon` | [manifest.md](lapis-p2p-sync/manifest.md#daemon) |

Overview, environment, config, data folder, status, timing, launcher flow and known limits:
[lapis-p2p-sync/README.md](lapis-p2p-sync/README.md). The device group it serves:
[lapis-p2p/group.md](lapis-p2p/group.md).

### lapis-remote-store (75 surfaces)

| Category | Surface | Doc |
| :--- | :--- | :--- |
| method | `authorize` | [methods.md](lapis-remote-store/methods.md#authorize) |
| method | `configure` | [methods.md](lapis-remote-store/methods.md#configure) |
| method | `forget` | [methods.md](lapis-remote-store/methods.md#forget) |
| method | `getBlob` | [methods.md](lapis-remote-store/methods.md#getblob) |
| method | `hasBlobs` | [methods.md](lapis-remote-store/methods.md#hasblobs) |
| method | `initialize` | [methods.md](lapis-remote-store/methods.md#initialize) |
| method | `lock` | [methods.md](lapis-remote-store/methods.md#lock) |
| method | `pullOps` | [methods.md](lapis-remote-store/methods.md#pullops) |
| method | `pushOps` | [methods.md](lapis-remote-store/methods.md#pushops) |
| method | `putBlob` | [methods.md](lapis-remote-store/methods.md#putblob) |
| method | `status` | [methods.md](lapis-remote-store/methods.md#status) |
| method | `test` | [methods.md](lapis-remote-store/methods.md#test) |
| method | `unlock` | [methods.md](lapis-remote-store/methods.md#unlock) |
| notification-in | `$/cancel` | [methods.md](lapis-remote-store/methods.md#cancel) |
| notification-in | `hostParamsChanged` | [methods.md](lapis-remote-store/methods.md#hostparamschanged) |
| notification-in | `shutdown` | [methods.md](lapis-remote-store/methods.md#shutdown) |
| notification-out | `authorized` | [methods.md](lapis-remote-store/methods.md#authorized) |
| notification-out | `log` | [methods.md](lapis-remote-store/methods.md#log) |
| notification-out | `progress` | [methods.md](lapis-remote-store/methods.md#progress) |
| rpc-code | `-32000` | [errors.md](lapis-remote-store/errors.md#-32000) |
| rpc-code | `-32601` | [errors.md](lapis-remote-store/errors.md#-32601) |
| error-code | `remote.already-initialized` | [errors.md](lapis-remote-store/errors.md#remotealready-initialized) |
| error-code | `remote.auth-required` | [errors.md](lapis-remote-store/errors.md#remoteauth-required) |
| error-code | `remote.bad-request` | [errors.md](lapis-remote-store/errors.md#remotebad-request) |
| error-code | `remote.blob-not-found` | [errors.md](lapis-remote-store/errors.md#remoteblob-not-found) |
| error-code | `remote.cursor-expired` | [errors.md](lapis-remote-store/errors.md#remotecursor-expired) |
| error-code | `remote.failed` | [errors.md](lapis-remote-store/errors.md#remotefailed) |
| error-code | `remote.format-mismatch` | [errors.md](lapis-remote-store/errors.md#remoteformat-mismatch) |
| error-code | `remote.integrity` | [errors.md](lapis-remote-store/errors.md#remoteintegrity) |
| error-code | `remote.invalid-config` | [errors.md](lapis-remote-store/errors.md#remoteinvalid-config) |
| error-code | `remote.io` | [errors.md](lapis-remote-store/errors.md#remoteio) |
| error-code | `remote.locked` | [errors.md](lapis-remote-store/errors.md#remotelocked) |
| error-code | `remote.not-found` | [errors.md](lapis-remote-store/errors.md#remotenot-found) |
| error-code | `remote.not-initialized` | [errors.md](lapis-remote-store/errors.md#remotenot-initialized) |
| error-code | `remote.oauth` | [errors.md](lapis-remote-store/errors.md#remoteoauth) |
| error-code | `remote.oauth-client-missing` | [errors.md](lapis-remote-store/errors.md#remoteoauth-client-missing) |
| error-code | `remote.offline` | [errors.md](lapis-remote-store/errors.md#remoteoffline) |
| error-code | `remote.secret-store-unavailable` | [errors.md](lapis-remote-store/errors.md#remotesecret-store-unavailable) |
| error-code | `remote.too-large` | [errors.md](lapis-remote-store/errors.md#remotetoo-large) |
| error-code | `remote.unknown-instance` | [errors.md](lapis-remote-store/errors.md#remoteunknown-instance) |
| error-code | `remote.wrong-passphrase` | [errors.md](lapis-remote-store/errors.md#remotewrong-passphrase) |
| error-code | `store.auth-required` | [errors.md](lapis-remote-store/errors.md#storeauth-required) |
| error-code | `store.backend` | [errors.md](lapis-remote-store/errors.md#storebackend) |
| error-code | `store.bad-request` | [errors.md](lapis-remote-store/errors.md#storebad-request) |
| error-code | `store.config` | [errors.md](lapis-remote-store/errors.md#storeconfig) |
| error-code | `store.format-mismatch` | [errors.md](lapis-remote-store/errors.md#storeformat-mismatch) |
| error-code | `store.integrity` | [errors.md](lapis-remote-store/errors.md#storeintegrity) |
| error-code | `store.io` | [errors.md](lapis-remote-store/errors.md#storeio) |
| error-code | `store.locked` | [errors.md](lapis-remote-store/errors.md#storelocked) |
| error-code | `store.not-found` | [errors.md](lapis-remote-store/errors.md#storenot-found) |
| error-code | `store.not-initialized` | [errors.md](lapis-remote-store/errors.md#storenot-initialized) |
| error-code | `store.oauth` | [errors.md](lapis-remote-store/errors.md#storeoauth) |
| error-code | `store.oauth-client-missing` | [errors.md](lapis-remote-store/errors.md#storeoauth-client-missing) |
| error-code | `store.offline` | [errors.md](lapis-remote-store/errors.md#storeoffline) |
| error-code | `store.secret-store-unavailable` | [errors.md](lapis-remote-store/errors.md#storesecret-store-unavailable) |
| error-code | `store.too-large` | [errors.md](lapis-remote-store/errors.md#storetoo-large) |
| error-code | `store.wrong-passphrase` | [errors.md](lapis-remote-store/errors.md#storewrong-passphrase) |
| env | `LAPIS_EXTENSION_KIND` | [manifest.md](lapis-remote-store/manifest.md#lapis_extension_kind) |
| kind | `Remote` | [manifest.md](lapis-remote-store/manifest.md#remote) |
| capability | `remote:store` | [manifest.md](lapis-remote-store/manifest.md#remotestore) |
| permission | `network` | [manifest.md](lapis-remote-store/manifest.md#network) |
| entry-point | `bin/lapis-remote-store` | [manifest.md](lapis-remote-store/manifest.md#binlapis-remote-store) |
| instance-config | `accessKeyId` | [manifest.md](lapis-remote-store/manifest.md#accesskeyid) |
| instance-config | `backend` | [manifest.md](lapis-remote-store/manifest.md#backend) |
| instance-config | `bucket` | [manifest.md](lapis-remote-store/manifest.md#bucket) |
| instance-config | `clientId` | [manifest.md](lapis-remote-store/manifest.md#clientid) |
| instance-config | `clientSecret` | [manifest.md](lapis-remote-store/manifest.md#clientsecret) |
| instance-config | `encryption` | [manifest.md](lapis-remote-store/manifest.md#encryption) |
| instance-config | `endpoint` | [manifest.md](lapis-remote-store/manifest.md#endpoint) |
| instance-config | `password` | [manifest.md](lapis-remote-store/manifest.md#password) |
| instance-config | `region` | [manifest.md](lapis-remote-store/manifest.md#region) |
| instance-config | `root` | [manifest.md](lapis-remote-store/manifest.md#root) |
| instance-config | `secretAccessKey` | [manifest.md](lapis-remote-store/manifest.md#secretaccesskey) |
| instance-config | `username` | [manifest.md](lapis-remote-store/manifest.md#username) |
| instance-config | `virtualHostStyle` | [manifest.md](lapis-remote-store/manifest.md#virtualhoststyle) |

Overview, layout, crypto, secrets, OAuth setup, instance config and known limits: [lapis-remote-store/README.md](lapis-remote-store/README.md).

## Known gaps

- The lapis-p2p daemon's own API (methods the sidecar does not call, event schema, CLI,
  config) is documented in the read-only
  [lapis-p2p repo](https://github.com/omgitsyasir/lapis-p2p/tree/v0.1.0), not here.
- `lapis-remote-store` never sends `remoteChanged` or `statusChanged` and reports no usage or
  quota (see its README, "Known limits"); those protocol members are not surfaces of it.
- The `lapis-p2p` device-group library (`src/group/`) has no wire of its own: its `group.*`
  codes and daemon calls are surfaces of `lapis-p2p`, and its Remote wire is the separate
  `lapis-p2p-sync` package. `lapis-p2p-sync` reports no usage or quota.
- `lapis-discord`'s host params (`applicationId`, `launcherVisible`, `language`), the
  `eventsDropped` event (sent unasked, so not in `service.events`) and the engine requests
  `getGame` / `getPresenceText` (core's methods) are documented in
  [lapis-discord/methods.md](lapis-discord/methods.md) but are not surfaces of their own.
- `shared/` holds no crate yet, so it has no surface.
- `tools/docs-check` reads the surface with plain text rules, not a Rust parser; a surface
  written in another style (for example a method name built at run time) would not be seen.

[sidecar]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.12/protocol/v1/lapis-extension-sidecar.md
[describe-schema]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.12/protocol/v1/lapis-describe.schema.json
[manifest-schema]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.12/protocol/v1/lapis-extension.schema.json
[package]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.12/protocol/v1/lapis-extension-package.md
[releases]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.12/protocol/v1/lapis-extension-releases.md
[tree]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.12/protocol/v1/lapis-tree-v1.md
[sync]: https://github.com/omgitsyasir/lapis-core/blob/v0.1.0-beta.12/protocol/v1/lapis-sync.md#6-remote-sidecar-protocol-p4-core-06
