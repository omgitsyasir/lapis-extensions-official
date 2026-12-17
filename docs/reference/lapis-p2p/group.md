# `lapis-p2p` device group (library)

The device-group Remote keeps an op log and content-addressed blobs in step across the
user's own devices over the lapis-p2p daemon v0.1.0 API as it is today. It is the module
`lapis_p2p::group` (`extensions/lapis-p2p/src/group/`).

## Status and scope

- **P5-ext-02a:** a sync, pass-driven library with offline tests against a fake daemon mesh.
- **P5-ext-02b:** launcher-owned membership (below), `engineDeviceId` in heads, per-member
  state, and the `GroupRemote` adapter (instances, reconnect, paging, parked `getBlob`,
  status detail). It ships in the separate package `lapis-p2p-sync` (kind `Remote`), whose
  binary carries the JSON-RPC wire: see [lapis-p2p-sync](../lapis-p2p-sync/README.md). The
  `lapis-p2p` Acquisition package is unchanged by it.
- **Later:** inbox compaction after acknowledgement, relaying other members' ops.

## Design overview

- Each device publishes an immutable share `lapis-sync` and never rewrites a file in it.
- Pairing belongs to the host (the launcher). Every paired peer with role `full` or `admin`
  is a member; the list is read live from `v1.peers.list`.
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
 "ops":[{"seq":1,"batchId":"b1","size":12,"blake3":"<64 hex>"},"..."],"blobIndex":1,
 "engineDeviceId":"9e2a0000-0000-4000-8000-000000000001"}
```

`engineDeviceId` is the engine's device id (`initialize.deviceId`, a lowercase UUID) of the
publishing device. It is optional: heads without it (02a builds) are admitted, and an invalid
value is ignored (treated as absent), never an integrity failure. The puller keeps the
verified value in `peers/<id>/state.json` and reports it per member.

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

The daemon serves a share to every `full` or `admin` peer, and also to any peer in the
entry's `allow`, or to every trusted peer (`restricted` included) when `allowAllTrusted` is
true. Members are `full` or `admin`, so the entry must be **closed**: `allow` absent or
empty, and `allowAllTrusted` absent or false.

`share::register` reads `v1.config.get {path:"shares"}`:

- No `lapis-sync` entry: it appends `{"name":"lapis-sync","path":<abs>,"allow":[]}` with
  `v1.config.set {path:"shares.-"}` and reads the list back.
- An entry with another path, or more than one entry: [`group.config`](#groupconfig),
  nothing is written.
- An entry with our path that is closed: left alone (no write).
- An entry with our path that is open: it writes `shares.<i>.allowAllTrusted` = `false` and
  `shares.<i>.allow` = `[]`, nothing else, reads the list back, and requires exactly one
  entry with our name and path that is closed, else `group.config`. A repair adds a `status`
  note.

It runs on `open` and again at the start of every `pass`, and before `push_ops`, `put_blob`
and a `get_blob` that starts a pull. On an error nothing is published, sent or pulled
(`push_ops` and `put_blob` still work while the daemon is down, since nobody can pull
then; no hint is sent). An entry removed while running is added again.

The daemon can address a share only by its index. If another writer adds or removes an
earlier share between the read and a write, the write lands on a different share: both
values only take access away, so that share becomes narrower, never wider, and no name or
path changes. If `lapis-sync` is then still open, the call fails and the next one repairs
it. `config.replace` is never used, and access is never widened.

**Other shares.** An open share of another name whose path is our share folder, a folder
above it (such as the data folder) or anything inside it would serve the same files. After
`lapis-sync` itself is in order, such a share is [`group.config`](#groupconfig), with the
same effect as above (nothing more is published, sent or pulled). The message names it; it is
never changed, so the host must close or move it. An `allow` or `allowAllTrusted` value of an
unexpected type counts as open. Closed shares and shares elsewhere are ignored, as is a path
that is not absolute (the daemon does not serve one). Paths are compared by whole folder
names, after links are followed (both with `..` resolved by the system and removed by name),
ignoring trailing separators, and on Windows also the letter case, `/` against `\` and the
`\\?\` prefix. Not recognised as the same folder: a network (UNC) path to a local folder, a
Linux bind mount, and a hard link to a single share file elsewhere. Only the path of each
share is compared: a link or junction somewhere inside another share that leads into the
folder is not looked for.

A share that was open between two checks was served in that time, and files already in the
folder stay readable through an overlapping share until it is closed. The host must never add
peers to the `allow` list of `lapis-sync` or set its `allowAllTrusted`, and must not share the
data folder or a folder above it.

## Membership

Membership is owned by the host. The launcher pairs devices (single-use invites) and sets
`v1.peer.role {peer, role: "full"}` on **both** sides; this code never pairs, sets a role,
renames or removes a peer.

- Members are every `v1.peers.list` entry with role `full` or `admin`, except this device.
  Peers with an invalid device id are skipped (never used in paths) and counted in `status`
  `notes`.
- The list is read on `open` and once at the start of every `pass` (the same answer gives
  the online state). A member that is gone or demoted on a **successful** list is dropped:
  its pending pulls are cancelled, `peers/<id>/` is deleted and its hint state is forgotten.
  A failed list never changes membership.
- Role changes and removals have no daemon event in v0.1.0, so they are seen at the next
  pass (at most 5 s with `lapis-p2p-sync`).
- No membership record is kept. On `open` a record P5-ext-02a left at
  `/extensions/dev.lapis.sync` is deleted best effort (`v1.config.get`, then
  `v1.config.unset`); a failure is only a `status` note.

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
   member `stuck` in `status`.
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
| `GroupStore::open(GroupConfig, Box<dyn Daemon + Send>, Receiver<DaemonInput>, Arc<dyn Clock>)` | creates folders, registers the share, recovers the outbox, reads members, loads cursors, deletes a legacy member record |
| `push_ops(batch_id, bytes) -> u64` | idempotent per batch id; writes op, page, deltas, head; prunes; sends hints |
| `pull_ops(cursor) -> PullResult` | one `pass`, then other members' inbox batches after the cursor (at most 256) |
| `has_blobs(&[hash]) -> Vec<hash>` | own blobs plus members' published indexes (at most 1024 asked) |
| `put_blob(hash, path) -> PutOutcome` | verifies BLAKE3 and size (256 MiB), places it, queues it for the next delta |
| `get_blob(hash, dest) -> u64` | copies a held blob; otherwise starts a pull and answers `group.pending` |
| `blob_index_complete() -> bool` | every member online with its published blob index fully fetched |
| `status() -> GroupStatus` | `{state, code?, message?, transferDirectory, members:[MemberView], notes?}`; never fails |
| `pass() -> PassReport` | reads members, drains events, scans the mailbox, admits, sends hints, drives pulls |
| `members() -> Vec<Member>` | `{deviceId, name, role}` as of the last successful list |

`MemberView` is `{deviceId, name, role, online, engineDeviceId?, lastPullAtMs?, headSeq,
fetchedSeq, pendingPulls, state}`. `state` is `offline` (not connected), `stuck` (a hint to
it has been in flight over 120 s), `behind` (`headSeq > fetchedSeq`) or `ok`. `lastPullAtMs`
is the wall-clock time of the last verified file admitted from it (persisted).

The cursor is compact JSON `{"v":1,"heads":{"<deviceId>":<seq>}}` of at most 64 KiB; a bad
one is [`group.bad-request`](#groupbad-request).

## Remote adapter (`GroupRemote`)

`group::remote::GroupRemote` adapts the store to one instance of a Remote (lapis-sync.md
section 6); `lapis-p2p-sync` drives it from its wire. It names no wire code: failures are
`RemoteFailure {UnknownInstance, NotConfigured, CursorExpired, BlobUnavailable,
BlobNotFound, Group(GroupError)}` and the status is `StatusView {kind: Ok | Degraded |
Offline | NotConfigured | Failed, message?, members}`.

| Call | Does |
| :--- | :--- |
| `new(dataDir, DaemonSource, clock, RemoteTiming, Limits)` | reads the bound id from `<dataDir>/instance.json`; nothing connects before `initialize` |
| `initialize(engineDeviceId?, remoteIds)` | keeps a valid engine id; forgets the bound id locally when not listed; returns the parked getBlob requests that forget dropped |
| `configure(remoteId)` | binds it (the last configured id wins; core enforces one instance), connects; never fails: an `instance.json` that cannot be written is kept as a reason that makes status `Failed` until a later configure saves it |
| `forget(remoteId) -> Vec<request>` | local state only (below); unknown ids are fine; returns the parked getBlob requests it dropped (answer them `UnknownInstance`) |
| `test`, `status`, `members(remoteId?)` | `status` never fails for the bound id |
| `push(remoteId, batchId, batchJson, count)` | `batchId` a lowercase UUID; empty batch writes nothing; idempotent |
| `pull_page(remoteId, cursor?, limit, maxBytes) -> Page` | one pass, then whole batches (see below) |
| `has`, `put`, `get(request, ...) -> Done / Parked / Failed`, `cancel(request)` | blobs |
| `tick() -> Vec<RemoteEvent>` | reconnect, background pass, parked blobs, notifications |

- **Daemon.** The opener returns the client, its events and the daemon's device id
  (`v1.status`). The group folder is `<dataDir>/<daemonDeviceId>/group/`, so another daemon
  profile never reuses this identity's share or seqs. A failed open or a lost connection is
  retried after 1 s, doubling to 30 s.
- **Passes.** `tick` runs a pass every 5 s while bound and connected (every 1 s while a
  `getBlob` is parked).
- **Pages.** A batch is taken when the page is empty or it keeps the page within `limit` ops
  and `maxBytes`; the first one that does not fit ends the page with `more` and is not
  consumed. The cursor advances only over taken batches. A stored batch that is not a JSON
  array, or is over 7 MiB, is skipped (the cursor moves past it) and logged. `""` or a cursor
  that does not decode is `CursorExpired`.
- **getBlob.** A held blob is copied at once. Otherwise the request is parked and re-checked
  after each pass: delivered → done; every holder offline or a pulled copy failed its hash →
  `BlobUnavailable`; no member lists it and every member is online with its blob index
  fully read → `BlobNotFound`, else `BlobUnavailable`; not delivered within 10 minutes →
  `BlobUnavailable`. A cancelled request is dropped and its path is never touched. `forget`
  drops parked requests and returns them; `shutdown` drops them unanswered.
- **Status.** An unsaved `instance.json` → `Failed` (first); not configured → `NotConfigured`; no connection → `Offline` (or `Failed` for a
  store error such as [`group.config`](#groupconfig)); store `error` → `Failed`; a member
  offline or stuck → `Degraded` ("N of M devices are offline or not answering"); else `Ok`.
- **forget** deletes `peers/`, `blob-incoming/`, `hints/` and the hint state in
  `outbox.json` (pulls in flight are cancelled first) and `instance.json`. It keeps `share/`
  and the rest of `outbox.json`, so seqs stay monotonic, and the share stays registered.
- **Notifications** (`RemoteEvent`): `RemoteChanged` after a pass admitted ops, at most every
  2 s; `StatusChanged` when the kind or a member's state changes, at most every 5 s with the
  last change always sent; `Log` for new store notes and skipped batches, one per second;
  `BlobDone` for parked requests.

## Limits

- Latency depends on hints and how often `pass` runs; the daemon has no app message channel
  (handover p2p-app-messages.md).
- Every pull and send leaves a transfer record until the daemon restarts, and a pull to an
  offline peer stays `requested` until cancelled (handover p2p-transfer-hygiene.md).
- No listing or existence call, hence index pages, blob-index deltas and hints (handover
  p2p-share-index.md).
- `full` grants more than sync needs: every share and service, relay and exit, and auto-accept
  of every push including offer cards; pairing has no device-group intent (handover
  p2p-device-group.md). The host must only make the user's own devices `full`.
- Role changes, renames, pairings and removals have no peer event, so membership is polled
  each pass (proposed handover p2p-peer-events.md).
- No relay between members: device C gets device B's ops only from B itself (or through
  another remote).
- No config compare-and-swap (it matters for the share append and repair) and no peer
  `lastSeenAt`; `lastPullAt` is only this device's own last successful pull (handover
  p2p-config-and-presence.md).
- A shared file must never be rewritten while it may be served (handover
  p2p-stabilisation.md).

The handover files live in the lapis-program repo (`handover/`), outside this repo.

## Host requirements

- The launcher pairs the user's devices and sets `v1.peer.role {role: "full"}` on both
  sides (N devices need N*(N-1)/2 pairings).
- It sets `daemon.controlAddress` in the `lapis-p2p-sync` extension config (see
  [its Config](../lapis-p2p-sync/README.md#config)).
- `transfer.directory` must be set, or the store runs in events-only mode.
- The offer handler (DESIGN section 6) must not reject or delete `lapis-sync-*.json` from
  members.

## Error codes

Every failure is a `GroupError {code, message}` displayed as `<code>: <message>` (messages
cut to 2048 bytes). Daemon errors map as: unavailable or `-32003` →
`group.daemon-unavailable`; anything else → `group.daemon-error` with the code and message
kept. `lapis-p2p-sync` maps these codes to its `remote.*` codes
([errors](../lapis-p2p-sync/errors.md)).

### `group.bad-request`

**Since** 0.1.0-beta.1 of lapis-p2p-sync (P5-ext-02b; library code in lapis-p2p)

**Params** n/a

**Result** n/a

**Errors** Retryable: no.

**Events** n/a

**Example** `group.bad-request: invalid batch id: "a b"`

**Notes** An invalid device id, batch id, hash, cursor, relative path or too many hashes
for `has_blobs`.

### `group.daemon-unavailable`

**Since** 0.1.0-beta.1 of lapis-p2p-sync (P5-ext-02b; library code in lapis-p2p)

**Params** n/a

**Result** n/a

**Errors** Retryable: yes.

**Events** n/a

**Example** `group.daemon-unavailable: daemon unavailable: v1.peers.list timed out`

**Notes** The daemon cannot be reached, its events connection was lost, or it answered
`-32003` (networking down). `pull_ops` still returns local results.

### `group.daemon-error`

**Since** 0.1.0-beta.1 of lapis-p2p-sync (P5-ext-02b; library code in lapis-p2p)

**Params** n/a

**Result** n/a

**Errors** Retryable: no.

**Events** n/a

**Example** `group.daemon-error: daemon error -32602: unknown peer DEVB-BBBB`

**Notes** Any other daemon error, or an unreadable answer (`-32603`).

### `group.peer-offline`

**Since** 0.1.0-beta.1 of lapis-p2p-sync (P5-ext-02b; library code in lapis-p2p)

**Params** n/a

**Result** n/a

**Errors** Retryable: yes.

**Events** n/a

**Example** `group.peer-offline: every member with blob <hash> is offline`

**Notes** `get_blob` of a blob only offline members list.

### `group.pending`

**Since** 0.1.0-beta.1 of lapis-p2p-sync (P5-ext-02b; library code in lapis-p2p)

**Params** n/a

**Result** n/a

**Errors** Retryable: yes.

**Events** n/a

**Example** `group.pending: blob <hash> is being pulled from DEVA-AAAA`

**Notes** `get_blob` started (or is waiting for) a pull; call `pass` and ask again.

### `group.not-found`

**Since** 0.1.0-beta.1 of lapis-p2p-sync (P5-ext-02b; library code in lapis-p2p)

**Params** n/a

**Result** n/a

**Errors** Retryable: no.

**Events** n/a

**Example** `group.not-found: no member has blob <hash>`

**Notes** No member's published blob index lists the hash.

### `group.integrity`

**Since** 0.1.0-beta.1 of lapis-p2p-sync (P5-ext-02b; library code in lapis-p2p)

**Params** n/a

**Result** n/a

**Errors** Retryable: no.

**Events** n/a

**Example** `group.integrity: blob <hash> from DEVA-AAAA hashes to <other>`

**Notes** A pulled head, page, delta, op or blob failed its checks (nothing is admitted and
the file is deleted), `put_blob` got a file with another hash, or a share name exists with
other bytes.

### `group.too-large`

**Since** 0.1.0-beta.1 of lapis-p2p-sync (P5-ext-02b; library code in lapis-p2p)

**Params** n/a

**Result** n/a

**Errors** Retryable: no.

**Events** n/a

**Example** `group.too-large: a batch may hold at most 16777216 bytes`

**Notes** A batch over 16 MiB, a blob over 256 MiB, or a head, page or delta over 1 MiB.

### `group.config`

**Since** 0.1.0-beta.1 of lapis-p2p-sync (P5-ext-02b; library code in lapis-p2p)

**Params** n/a

**Result** n/a

**Errors** Retryable: no.

**Events** n/a

**Example** `group.config: share lapis-sync points somewhere else (["/elsewhere"])`

**Notes** Share `lapis-sync` exists with another path, or `shares` is not a list, or the
share is open to peers that are not members and could not be closed, or an open share of
another name covers the `lapis-sync` folder or lies inside it (the message names it) (see
[Share registration](#share-registration)).

### `group.io`

**Since** 0.1.0-beta.1 of lapis-p2p-sync (P5-ext-02b; library code in lapis-p2p)

**Params** n/a

**Result** n/a

**Errors** Retryable: no.

**Events** n/a

**Example** `group.io: Access is denied. (os error 5)`

**Notes** A local file operation failed or a local state file is unreadable.
