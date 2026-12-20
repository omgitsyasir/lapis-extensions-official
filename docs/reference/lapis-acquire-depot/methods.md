# `lapis-acquire-depot` methods

The sidecar serves one `acquire` request per process (see
[sidecar protocol][sidecar]); `cancel` is the only notification it reads.

### `acquire`

**Since** 0.1.0-beta.1

**Params** `protocolVersion` (1 or 2 accepted), `capability`, `jobId`, `canonicalId` (`steam:<appId>`),
`title`, `stagingDir`, `dataDir`, `driverState`, `attempt`; additive optional fields `mode`
(`full`/`delta`), `existingInstallDir`, `installedVersion` (`{buildId?, branch?, depots?: [{depotId, manifestId?}]}`)
and `selection` (`branch`, `os`, `osarch`, `language`, `includeDlc`, `dlcIds`, `depotIds`).

**Result** `result.content` with `version` (`buildId`, `branch`, `label`, `updatedAt`, `depots`)
and `actions` (launch actions discovered from PICS metadata or a staging-folder scan).

**Errors** JSON-RPC error with `data.code`: `depot.no-sources`, `depot.manifest-not-found`,
`depot.no-depots`, `depot.invalid-appid`, `depot.unsupported-id`, `depot.bad-request`,
`depot.bad-params`, `depot.unknown-method`, `depot.missing-config`, `depot.cancelled`,
`depot.download-failed`, `depot.bad-request` (invalid downloader request), `depot.invalid-cdn`.

**Events** `progress`, `log`, `driverState` notifications before the response.

**Example** `{"jsonrpc":"2.0","id":1,"method":"acquire","params":{"protocolVersion":1,"capability":"acquisition:depot","jobId":"…","canonicalId":"steam:440","title":"Team Fortress 2","stagingDir":"C:\\stage","dataDir":"C:\\data","driverState":null,"attempt":1}}`

**Notes** With no configured manifest sources and no usable local archive the answer is
`depot.no-sources` (not retryable) with an action telling the player to add endpoints in
Extensions → Lapis Depot → Configure. Delta mode copies only files listed in the new manifests
plus `.DepotDownloader/` from the read-only existing install into staging; completed depots are
persisted in `driverState` and skipped on a resume. The downloader never writes outside `stagingDir`.

### `cancel`

**Since** 0.1.0-beta.1

**Params** `{"jsonrpc":"2.0","method":"cancel"}` (no id)

**Result** n/a

**Errors** n/a

**Events** n/a

**Example** `{"jsonrpc":"2.0","method":"cancel"}`

**Notes** Stops the download; `driverState` is saved and the response is `depot.cancelled`
(-32000, retryable). The end of stdin is not a cancel.
