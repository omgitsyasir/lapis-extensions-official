# `lapis-p2p` device group (library)

The device-group Remote keeps an op log and content-addressed blobs in step across the
user's own devices over the lapis-p2p daemon v0.1.0 API as it is today. It is the module
`lapis_p2p::group` (`extensions/lapis-p2p/src/group/`).

## Status and scope

- **P5-ext-02a (this):** a sync, pass-driven library with offline tests against a fake
  daemon mesh. There is no new binary, no manifest change, no version bump and no release.
- **P5-ext-02b (after core P4-core-06 is stamped):** the Remote JSON-RPC wire layer, a binary
  or entry point, the manifest `provides`, packaging, a long-lived process loop with timers
  and a blocking `get_blob`, and inbox compaction after acknowledgement.

## Design overview

- Each device publishes an immutable share `lapis-sync` and never rewrites a file in it.
- Members are paired by invite and given the `full` role on both sides. The member list
  lives in the daemon config at `/extensions/dev.lapis.sync`.
- After each push the pusher sends a tiny hint file to every online member. The receiver's
  daemon auto-accepts it into its `transfer.directory`, which works as a mailbox.
- A pass scans the mailbox, pulls the hinted head and then single files (index pages,
  blob-index deltas, op batches) with `v1.transfer.pull`, verifies them and admits ops to a
  per-member inbox in seq order.
- `GroupStore` mirrors the `Store` API of `lapis-remote-store`, but it is sync and uses
  `&mut self`.

## Data folder and share layout

`<dataDir>/group/`:

| Path | What |
| :--- | :--- |
| `share/` | root of share `lapis-sync`; every file is immutable |
| `share/heads/<seq:020>.json` | one head per pushed batch (pruned, see below) |
| `share/index/<page:020>.json` | full op-index pages of 256 entries |
| `share/ops/<seq:020>-<batchId>.json` | the raw batch bytes |
| `share/blobidx/<n:020>.json` | blob-index deltas, `n` from 1 |
| `share/blobs/<hash[0..2]>/<hash>` | blobs by BLAKE3 hex |
| `tmp/` | temp files (same volume as `share/`, outside it) |
| `hints/<peerId>/lapis-sync-<selfId>-<seq>.json` | outgoing hint files |
| `outbox.json` | `{v:1, pendingBlobs:[hex], hints:{<peer>:{deliveredSeq, inFlight?:{seq, transferId}}}}` |
| `peers/<peerId>/state.json` | the per-peer cursor |
| `peers/<peerId>/head.json`, `index/<page:020>.json` | verified copies of the peer's head and pages |
| `peers/<peerId>/blobs.idx` | the peer's published blob hashes, one per line, append-only |
| `peers/<peerId>/inbox/<seq:020>-<batchId>.json` | verified op batches |
| `peers/<peerId>/incoming/{heads,index,blobidx,ops}/` | pull targets, one per kind |
| `blob-incoming/<hash>/` | blob pull targets |

Index pages and blob-index deltas exist because the daemon has no listing call and op file
names contain a batch id a puller cannot guess.

Head (at most 1 MiB), with `P = N / 256` and `ops` the seqs `P*256+1 ..= N`:

```json
{"v":1,"deviceId":"DEVA-AAAA","seq":3,"createdAtMs":1765800000000,"pages":0,
 "ops":[{"seq":1,"batchId":"b1","size":12,"blake3":"<64 hex>"},"..."],"blobIndex":1}
```

Index page: `{"v":1,"deviceId","page":p,"ops":[256 entries for p*256+1 ..= (p+1)*256]}`,
written once when seq `(p+1)*256` is pushed. Blob-index delta:
`{"v":1,"deviceId","n":n,"hashes":[at most 4096 hex]}`.

Pullers check every field: the device id, the requested seq, a contiguous tail, a
consistent `pages`, and a `blobIndex` that never decreases. A mismatch is
[`group.integrity`](#groupintegrity) and nothing is admitted.

## Writing files

The daemon re-opens a shared file by path while serving it, so a share file must never be
rewritten. `fsx::place_new` is the only way a file enters `share/`: write and sync a temp
file in `tmp/`, hard-link it to the new name (an atomic no-clobber link on NTFS and Unix),
then remove the temp file. An existing name with equal bytes counts as written; with other
bytes it is `group.integrity`. Without hard links it falls back to an existence check plus a
rename. Local state files (`outbox.json`, `state.json`, `head.json`) are replaced with a
temp file and a rename; they are not in the share.

Heads are the only share files ever deleted: after each push the newest 16 are kept, and an
older head goes only when the next newer head is at least 1 hour old. A failed prune does not
fail the push (the batch is already published); it is logged to stderr and listed in
`status` `notes`. Ops, pages, deltas and
blobs are kept (no compaction in 02a).

## Share registration

`share::register` reads `v1.config.get {path:"shares"}`. An entry `lapis-sync` with our
path is left alone (no write); one with another path is [`group.config`](#groupconfig).
Otherwise it appends `{"name":"lapis-sync","path":<abs>,"allow":[]}` with
`v1.config.set {path:"shares.-"}` and reads the list back. `allow` stays empty because
`full` peers may pull every share. `config.replace` and `allowAllTrusted` are never used.

## Membership and adding a device

The record at `/extensions/dev.lapis.sync` is `{"v":1,"members":[{"deviceId","name",
"addedAtMs"}]}`. It is written whole with `v1.config.set` and read back; the daemon has no
compare-and-swap, so a concurrent writer can be lost (a documented limit). Entries whose
device id is invalid are skipped on load (never used in paths) and counted in `status`
`notes`; the next member-list write drops them.

1. Device A: `invite(ttl)` calls `v1.pair.start {mode:"invite", ttlSeconds?}` and returns
   the URI. The user carries it to device B.
2. Device B: `accept_invite(uri, name?)` calls `v1.pair.accept`, then `v1.peer.role {peer:A,
   role:"full"}`, then adds A as a member.
3. Device A: the next `pass` sees `pair.succeeded` for its session and calls `v1.peer.role
   {peer:B, role:"full"}`, an optional `v1.peer.set {peer, name}`, and adds B.

`promote(id, name?)` does step 3 by hand for an already paired peer (after A restarted
mid-invite, or when B does not run this code). The other device must also promote this one;
pairing leaves both sides `restricted` (handover p2p-device-group.md).
`remove_device(id)` cancels its pulls, calls `v1.peers.remove`, drops the member and deletes
`peers/<id>/`.

## Head discovery

Hint mailbox, no probing:

1. After every push the pusher sends `hints/<peer>/lapis-sync-<selfId>-<seq>.json`
   (`{"v":1,"deviceId","seq"}`) with `v1.transfer.send` to each connected member that has not
   been told this seq. At most one hint is in flight per member; when it ends only the newest
   seq is sent. Every `pass` (and so every reconnect) re-sends to members that are behind.
2. An outgoing `transfer.completed` records `deliveredSeq` in `outbox.json`; a failure just
   clears the in-flight hint. The hint file is deleted either way. On `open`, hints a previous
   process left in flight are settled with one `v1.transfer.list` (completed marks them
   delivered; failed, cancelled, rejected or unknown clears them so they are sent again),
   because their end event went to that process. A hint in flight longer than 120 s marks the
   member `degraded` in `status`.
3. The receiver's daemon auto-accepts the hint into `transfer.directory`. Every pass looks at
   up to 1024 entries of that folder, takes regular files of at most 4 KiB from members,
   records their seqs, persists them, then deletes the files. Files of non-members are left
   alone. When `transfer.directory` is unset (`v1.config.get` says "config path not found")
   the store runs in events-only mode and `status` says `transferDirectory: false`: the hint is
   read from the `transfer.completed` event's name, and the folder the daemon actually used
   (its default `<state dir>/received`) is learned from that transfer's `directory` in one
   `v1.transfer.list`, then scanned and cleaned the same way, so hint files are deleted in
   either location. A daemon that cannot be reached on `open` fails the open; any other
   `transfer.directory` error is a `status` note.
4. Hints are advisory: `knownHead` advances only after `heads/<hintMax>` is pulled and
   verified. The newest 16 hinted seqs above `knownHead` are kept per member; a head the peer
   no longer has ("share not available") or a bad head drops only that hint, and `hintMax`
   falls back to the newest other hint (or `knownHead`), so a spoofed or pruned head does not
   discard newer genuine hints.
5. The puller never probes `heads/<n+1>`: each miss would leave a failed transfer record
   until the daemon restarts.

Trade-offs: one small transfer of latency when both sides are online; one send record per
online member per push (coalesced by the in-flight cap); it depends on the host setting
`transfer.directory` and not rejecting `lapis-sync-*.json`; a spoofed hint from a member costs
at most one failed pull.

## Pull engine

`engine::plan` is pure. Per member, in order:

1. Cancel pulls with no start or progress for 120 s (monotonic clock), whether or not the
   peer is online.
2. When offline, nothing else.
3. Pull the hinted head when `hintMax > knownHead`.
4. Pull missing index pages needed for `fetchedSeq + 1 ..`.
5. Pull the next blob-index delta up to the head's `blobIndex`.
6. Pull ops `fetchedSeq + 1 ..` whose entry is known.

Bounds: at most 4 pending pulls per member, 16 new pulls per pass, 256 ops admitted per
pass, 1024 receive-folder entries looked at per pass. Ops are admitted only contiguously; an early op waits in `incoming/ops/`. Blob pulls use
`autoSources`. On `events.dropped` one `v1.transfer.list` settles missed ends. On `open`, pulls
a previous process left are cancelled and planned again (an interrupted blob pull restarts).

## Store API

| Call | Does |
| :--- | :--- |
| `GroupStore::open(GroupConfig, Box<dyn Daemon + Send>, Receiver<DaemonInput>, Arc<dyn Clock>)` | creates folders, registers the share, recovers the outbox, loads members and cursors |
| `push_ops(batch_id, bytes) -> u64` | idempotent per batch id; writes op, page, deltas, head; prunes; sends hints |
| `pull_ops(cursor) -> PullResult` | one `pass`, then other members' inbox batches after the cursor (at most 256) |
| `has_blobs(&[hash]) -> Vec<hash>` | own blobs plus members' published indexes (at most 1024 asked) |
| `put_blob(hash, path) -> PutOutcome` | verifies BLAKE3 and size (256 MiB), places it, queues it for the next delta |
| `get_blob(hash, dest) -> u64` | copies a held blob; otherwise starts a pull and answers `group.pending` |
| `status() -> GroupStatus` | `{state, code?, message?, transferDirectory, peers:[{deviceId, name, role, online, knownHead, fetchedSeq, pendingPulls, degraded}], notes?}`; never fails |
| `pass() -> PassReport` | drains events, scans the mailbox, admits, sends hints, drives pulls |
| `invite`, `accept_invite`, `cancel_invite`, `promote`, `remove_device`, `members` | membership |

The cursor is compact JSON `{"v":1,"heads":{"<deviceId>":<seq>}}` of at most 64 KiB; a bad
one is [`group.bad-request`](#groupbad-request).

## Limits

- Latency depends on hints and how often `pass` runs; the daemon has no app message channel
  (handover p2p-app-messages.md).
- Every pull and send leaves a transfer record until the daemon restarts, and a pull to an
  offline peer stays `requested` until cancelled (handover p2p-transfer-hygiene.md).
- No listing or existence call, hence index pages, blob-index deltas and hints (handover
  p2p-share-index.md).
- `full` grants more than sync needs: every share and service, relay and exit, and auto-accept
  of every push including offer cards; pairing has no device-group intent (handover
  p2p-device-group.md).
- No config compare-and-swap and no peer `lastSeenAt` (handover p2p-config-and-presence.md).
- A shared file must never be rewritten while it may be served (handover
  p2p-stabilisation.md).

The handover files live in the lapis-program repo (`handover/`), outside this repo.

## Host requirements (L5 and 02b)

- `transfer.directory` must be set, or the store runs in events-only mode.
- The offer handler (DESIGN section 6) must not reject or delete `lapis-sync-*.json` from
  members.

## Error codes

Every failure is a `GroupError {code, message}` displayed as `<code>: <message>` (messages
cut to 2048 bytes). Daemon errors map as: unavailable or `-32003` →
`group.daemon-unavailable`; `-32004` or `-32002` → `group.pair-failed`; anything else →
`group.daemon-error` with the code and message kept.

### `group.bad-request`

**Since** Unreleased (P5-ext-02a library; first shipped with P5-ext-02b)

**Params** n/a

**Result** n/a

**Errors** Retryable: no.

**Events** n/a

**Example** `group.bad-request: invalid batch id: "a b"`

**Notes** An invalid device id, batch id, hash, cursor, ttl, invite, relative path or too
many hashes for `has_blobs`.

### `group.daemon-unavailable`

**Since** Unreleased (P5-ext-02a library; first shipped with P5-ext-02b)

**Params** n/a

**Result** n/a

**Errors** Retryable: yes.

**Events** n/a

**Example** `group.daemon-unavailable: daemon unavailable: v1.peers.list timed out`

**Notes** The daemon cannot be reached, its events connection was lost, or it answered
`-32003` (networking down). `pull_ops` still returns local results.

### `group.daemon-error`

**Since** Unreleased (P5-ext-02a library; first shipped with P5-ext-02b)

**Params** n/a

**Result** n/a

**Errors** Retryable: no.

**Events** n/a

**Example** `group.daemon-error: daemon error -32602: unknown peer DEVB-BBBB`

**Notes** Any other daemon error, or an unreadable answer (`-32603`).

### `group.not-member`

**Since** Unreleased (P5-ext-02a library; first shipped with P5-ext-02b)

**Params** n/a

**Result** n/a

**Errors** Retryable: no.

**Events** n/a

**Example** `group.not-member: DEVB-BBBB is not a member`

**Notes** `remove_device` of a device that is not in the member list.

### `group.peer-offline`

**Since** Unreleased (P5-ext-02a library; first shipped with P5-ext-02b)

**Params** n/a

**Result** n/a

**Errors** Retryable: yes.

**Events** n/a

**Example** `group.peer-offline: every member with blob <hash> is offline`

**Notes** `get_blob` of a blob only offline members list.

### `group.pending`

**Since** Unreleased (P5-ext-02a library; first shipped with P5-ext-02b)

**Params** n/a

**Result** n/a

**Errors** Retryable: yes.

**Events** n/a

**Example** `group.pending: blob <hash> is being pulled from DEVA-AAAA`

**Notes** `get_blob` started (or is waiting for) a pull; call `pass` and ask again.

### `group.not-found`

**Since** Unreleased (P5-ext-02a library; first shipped with P5-ext-02b)

**Params** n/a

**Result** n/a

**Errors** Retryable: no.

**Events** n/a

**Example** `group.not-found: no member has blob <hash>`

**Notes** No member's published blob index lists the hash.

### `group.integrity`

**Since** Unreleased (P5-ext-02a library; first shipped with P5-ext-02b)

**Params** n/a

**Result** n/a

**Errors** Retryable: no.

**Events** n/a

**Example** `group.integrity: blob <hash> from DEVA-AAAA hashes to <other>`

**Notes** A pulled head, page, delta, op or blob failed its checks (nothing is admitted and
the file is deleted), `put_blob` got a file with another hash, or a share name exists with
other bytes.

### `group.too-large`

**Since** Unreleased (P5-ext-02a library; first shipped with P5-ext-02b)

**Params** n/a

**Result** n/a

**Errors** Retryable: no.

**Events** n/a

**Example** `group.too-large: a batch may hold at most 16777216 bytes`

**Notes** A batch over 16 MiB, a blob over 256 MiB, or a head, page or delta over 1 MiB.

### `group.config`

**Since** Unreleased (P5-ext-02a library; first shipped with P5-ext-02b)

**Params** n/a

**Result** n/a

**Errors** Retryable: no.

**Events** n/a

**Example** `group.config: share lapis-sync points somewhere else (["/elsewhere"])`

**Notes** Share `lapis-sync` exists with another path, `shares` is not a list, or the member
record is unreadable or changed while it was saved.

### `group.pair-failed`

**Since** Unreleased (P5-ext-02a library; first shipped with P5-ext-02b)

**Params** n/a

**Result** n/a

**Errors** Retryable: no.

**Events** Also reported by `status` after a `pair.failed` event with `final` for an invite
of this process.

**Example** `group.pair-failed: daemon error -32004: wrong or unknown code`

**Notes** A wrong, expired or used invite (`-32004`), an already paired device (`-32002`),
or no invite returned.

### `group.io`

**Since** Unreleased (P5-ext-02a library; first shipped with P5-ext-02b)

**Params** n/a

**Result** n/a

**Errors** Retryable: no.

**Events** n/a

**Example** `group.io: Access is denied. (os error 5)`

**Notes** A local file operation failed or a local state file is unreadable.
