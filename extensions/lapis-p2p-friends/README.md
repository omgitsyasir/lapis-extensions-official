# lapis-p2p-friends

Friends transport for Lapis (P9-ext-01): a `Service` sidecar with the permission `friends`
that moves opaque, size-capped messages between lapis-core and lapis-p2p peers.

Status: contract-first, not released. It waits for a lapis-core release with the `friends`
permission (v0.1.0-beta.11 has none) and the lapis-p2p app channel; until then it runs against an in-process fake (cargo feature `fake`, tests only).

Reference: [docs/reference/lapis-p2p-friends/](../../docs/reference/lapis-p2p-friends/README.md).
