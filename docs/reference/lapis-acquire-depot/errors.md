# `lapis-acquire-depot` errors

### `-32000`

**Since** 0.1.0-beta.1

**Params** n/a

**Result** n/a

**Errors** Every coded acquire failure uses JSON-RPC code -32000 with `data.code` (the `depot.*`
values in [methods.md](methods.md)).

**Events** n/a

**Example** `{"jsonrpc":"2.0","id":1,"error":{"code":-32000,"message":"…","data":{"code":"depot.download-failed","retryable":true}}}`

**Notes** Bad params use -32602 instead.
