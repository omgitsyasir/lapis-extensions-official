# lapis-p2p-friends

Friends transport for Lapis (P9-ext-01): a `Service` sidecar with the permission `friends`
that moves opaque, size-capped messages between lapis-core and lapis-p2p peers.

Needs lapis-core v0.1.0-beta.12 (permission `friends`). Until the lapis-p2p app channel is wired,
messages sent through a real daemon are `unreachable`; pairing and online state work.

Reference: [docs/reference/lapis-p2p-friends/](../../docs/reference/lapis-p2p-friends/README.md).
