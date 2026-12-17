# `fixtures/p2p-friends/`

Provisional wire fixtures for `lapis-p2p-friends`, derived from the contract text
(`p9-identity-friends`, lapis-program) because lapis-core is pinned at beta.11, which publishes none for
the friends methods. They are in `contract/`, one JSON file per exchange, and every file says so in a
top-level member:

```json
"_provisional": "replace with lapis-core friend fixtures when core publishes them (P9-core-03)"
```

## Format

Core's exchange format, as in `fixtures/core/sidecar/`: `description`, `direction`
(`host-sidecar`) and `exchange`, a list of steps. A step is `{"send": <message>}` (host to
sidecar) or `{"expect": <message>}` (sidecar to host). An `expect` with an `id` is the answer to
that request; one without is a notification (matched by method, in order per method).

The only thing that is not core's is the marker above (`_provisional`). Nothing else is added:
no `world` member and no placeholders, so replaying core's own files needs no special reading.
What a file needs around it (a peer that is offline, a daemon without app messages, a message
waiting at start, an invite made by another device) is a Rust table in
`extensions/lapis-p2p-friends/tests/support/setup.rs`, keyed by file name; the default world is
this device `ME-0001`, a restricted friend `FRIEND-0002` that is online and listening, a
stranger `FRIENDTWO-0003` and a full peer `OWN-0004`. The same table lists, per file, the
fields that vary and are not compared (for example the pairing text a device makes, or an
error's human message); the files hold a concrete value there. The replay overwrites
`params.pairing` of a `friend.pairAccept` send with the invite it created, when the table names
an inviting device.

`initialize` is not repeated in most files: `fixtures/core/sidecar/initialize/service.json` is a
real core fixture and is replayed by `tests/contract_replay.rs`. The replay itself does the
host's start (`initialize`, then waits for the session) before each exchange, so the ids in
those files start at 2. A file that starts with `initialize` (`transport-ids.json` does, with
core's own exchange) is played from its first step and its `initialize` is used instead of the
replay's.

## Files

`send-delivered`, `send-all-of-mixed`, `send-queued-with-ttl`, `send-offline-without-ttl-unreachable`,
`send-app-messages-missing-unreachable`, `send-own-scope-to-friend-unreachable`, `pair-start`, `pair-accept`, `pair-accept-rejected`,
`received`, `peer-seen-online`, `peer-seen-offline`, `peer-seen-last-seen`, `transport-ids`,
`status-ok`, `status-app-messages-missing`, `forget-peer-restricted`, `forget-peer-own`,
`forget-peer-unknown`, `forget-peer-remove-queued`, `forget-peer-block-queued`, `forget-peer-bad-cause`. `tests/contract_fixtures.rs` lists the folder against
a constant and against the setup table, both ways; `tests/contract_replay.rs` replays every file through `serve()` against the fake and
checks that every `friend.*` method and notification of the contract is covered.

## Swap when lapis-core publishes friend fixtures (P9-core-03)

1. Bump the pin to the release that has them and re-vendor `fixtures/core/` (see `fixtures/core/README.md`).
2. Copy core's friend fixtures byte-for-byte into `fixtures/core/sidecar/friends/` and add them to
   the table in `fixtures/core/README.md` with their blob hashes.
3. Re-key the table in `tests/support/setup.rs` by core's file names (what each needs around it,
   and the fields not compared) and point `tests/contract_replay.rs` at the new folder.
4. Delete `fixtures/p2p-friends/` and `FILES` in `tests/contract_fixtures.rs`
   (the test `no_core_friend_fixtures_are_vendored_yet` fails while both exist, on purpose).
5. Reconcile any shape difference in `src/contract/`.
