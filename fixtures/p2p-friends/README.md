# `fixtures/p2p-friends/`

Provisional wire fixtures for `lapis-p2p-friends`, derived from the contract text
(`p9-identity-friends`, lapis-program) because lapis-core v0.1.0-beta.10 publishes none for the
friends methods. They are in `contract/`, one JSON file per exchange, and every file says so in a
top-level member:

```json
"_provisional": "replace with lapis-core fixtures at v0.1.0-beta.11"
```

## Format

Core's exchange format, as in `fixtures/core/sidecar/`: `description`, `direction`
(`host-sidecar`) and `exchange`, a list of steps. A step is `{"send": <message>}` (host to
sidecar) or `{"expect": <message>}` (sidecar to host). An `expect` with an `id` is the answer to
that request; one without is a notification (matched by method, in order per method).

Two things are ours, absent from core's files, so replaying core's own files needs neither:

- a top-level `world` member that describes the fake network the exchange runs against
  (`appMessages: false`, `offline: [ids]`, `lastSeenAtMs`, `pairInviteFrom`, `incoming`);
  without it the replay uses the default world (this device `ME-0001`, a restricted friend
  `FRIEND-0002` that is online and listening, a stranger `FRIENDTWO-0003`, an own device `OWN-0004`);
- the placeholders `"<any>"` (matches any value) and `"<invite>"` (the pairing text of
  `pairInviteFrom`).

`initialize` is not repeated here: `fixtures/core/sidecar/initialize/service.json` is a real core
fixture and is replayed by `tests/contract_replay.rs`. The replay itself does the host's start
(`initialize`, then waits for the session) before each exchange; the ids in the files start at 2.

## Files

`send-delivered`, `send-all-of-mixed`, `send-queued-with-ttl`, `send-offline-without-ttl-unreachable`,
`send-app-messages-missing-unreachable`, `pair-start`, `pair-accept`, `pair-accept-rejected`,
`received`, `peer-seen-online`, `peer-seen-offline`, `peer-seen-last-seen`, `transport-ids`,
`status-ok`, `status-app-messages-missing`. `tests/contract_fixtures.rs` lists the folder against
a constant; `tests/contract_replay.rs` replays every file through `serve()` against the fake and
checks that every `friend.*` method and notification of the contract is covered.

## Swap at lapis-core v0.1.0-beta.11

1. Bump the pin and re-vendor `fixtures/core/` (see `fixtures/core/README.md`).
2. Copy core's friend fixtures byte-for-byte into `fixtures/core/sidecar/friends/` and add them to
   the table in `fixtures/core/README.md` with their blob hashes.
3. Delete `fixtures/p2p-friends/` and shrink `FILES` in `tests/contract_fixtures.rs`
   (the test `no_core_friend_fixtures_are_vendored_yet` fails while both exist, on purpose).
4. Point `tests/contract_replay.rs` at the new folder (default world, no `world` member) and
   reconcile any shape difference in `src/contract/`.
