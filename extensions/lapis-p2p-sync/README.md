# lapis-p2p-sync

The device-group Remote of Lapis sync (kind `Remote`, provides `remote:p2p-group`): one
long-lived sidecar that keeps the op log and blobs in step across the user's own devices
through the lapis-p2p daemon the launcher supervises. The group library itself lives in
`extensions/lapis-p2p` (`lapis_p2p::group`).

Reference: [docs/reference/lapis-p2p-sync/](../../docs/reference/lapis-p2p-sync/README.md).
