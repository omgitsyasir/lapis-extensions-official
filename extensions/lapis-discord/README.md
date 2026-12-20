# lapis-discord

Discord Rich Presence for Lapis (kind `Service`, permission `library`): one long-lived sidecar
that hears this device's run events from the engine, reads each game with `getGame` and its
rich-presence text with `getPresenceText`, and shows what you play on your Discord profile
through the local Discord client's IPC (Windows named pipe, Unix socket). Defaults for all games
live in the extension config (`config.schema.json`), per-game overrides in the game settings
(`game-settings.schema.json`); both are copied inline into the manifests.

- Host params: `applicationId` (the host's Discord application, used when a game has none of
  its own), `language` (presence text language, supplied by the engine) and `launcherVisible`
  (gates the "Browsing library" presence). No application id is compiled in.
- Permission `library`: without it the engine refuses `getGame` and the service reports
  `discord.library-missing` in its status.
- Linux: focus and idle (`hideUnfocused`, `idleHideMinutes`) are read on X11 only (`DISPLAY`,
  else `:0`); on Wayland they are unknown, which never hides. The Discord socket is looked for
  in the usual runtime folders, `/run/user/<uid>` first when `XDG_RUNTIME_DIR` is unset.

Status: 0.1.0-beta.6 reports connection/handshake failures (while Discord is detected) and
Discord's `SET_ACTIVITY` rejections as the `status` problem instead of hiding them, and maps a
handshake timeout to `discord.handshake`. A silent handshake timeout on a valid application id
usually means the Discord application does not have the Discord Social SDK enabled in the
Developer Portal (Discord Social SDK > Getting Started > Submit).

`cargo build -p lapis-discord` builds the sidecar; `just stage lapis-discord <platform>` stages
it and `just package lapis-discord <platform>` packs it (needs a `lapis-extpack` of
v0.1.0-beta.11 or later). Version 0.1.0-beta.4 also needs a core 0.1.0-beta.11 host, because
its settings schemas use nullable types. Releases are tagged `lapis-discord-vX.Y.Z[-pre]`.

Reference: [docs/reference/lapis-discord/](../../docs/reference/lapis-discord/README.md)
(methods, errors, settings, manifest).
