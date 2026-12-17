# CLAUDE.md — `lapis-extensions-official`

## Repo Purpose & Layout
Rust monorepo for official Lapis extensions.
- `extensions/lapis-meta-steam/` — Steam metadata & achievement schema provider implementing `lapis-core`'s `MetadataProvider` / `describe` contract (`6j`).
- `extensions/lapis-p2p/` — Peer-to-peer game transfer extension.
- `extensions/lapis-p2p-sync/` — Device-group Remote (kind `Remote`, `remote:p2p-group`): sidecar wire over `lapis_p2p::group`; separate package from `lapis-p2p`, launcher-owned pairing and roles.
- `extensions/lapis-remote-store/` — Cloud remote store (OpenDAL 0.57; S3/Drive/OneDrive/Dropbox/WebDAV) with client-side encryption; Remote extension (sidecar binary, protocol v1 on core beta.10).
- `extensions/lapis-discord/` — Discord Rich Presence; Service extension (sidecar binary, protocol v1 on core beta.10, permission `library`).
- `extensions/lapis-p2p-friends/` — Friends transport Service (kind `Service`, permission `friends`) on an AppChannel seam with an in-process fake; contract-first, not released; `fixtures/p2p-friends/` holds provisional contract fixtures.
- `shared/` — Reserved for shared Rust helper crates; currently empty (no crate yet).
- `fixtures/` — Committed offline fixtures (`steam/`, `p2p/`, `p2p-friends/` = provisional contract fixtures, `core/` = vendored lapis-core protocol fixtures) for deterministic tests; `mock_dumps/` is gitignored local raw dumps that no test reads.
- `docs/reference/` — Reference docs for every public surface (ROADMAP section 3 template); `just docs-check` checks them (non-blocking until P2).
- `tools/docs-check/` — Workspace tool behind `just docs-check` (`publish = false`).
- `packaging/` — Scripts to stage, pack and verify release archives for `lapis-core` (`6k`); packages are unsigned and carry per-file BLAKE3 hashes for integrity.

## Engineering Guardrails
- **MSRV & Lints:** Maintain Rust 1.90 compatibility (`rust-version = "1.90"`) and workspace `unsafe_code = "forbid"` + `clippy::all = "deny"`.
- **Offline-first tests:** Unit and integration tests in `just verify` must never hit the live internet or require API keys; use `fixtures/`. Any live smoke tests must be `#[ignore]` and read keys from environment variables, or from a local secrets file outside the repo (`F:\Projects\.secrets\`) as a fallback; keys are never hardcoded, logged or committed.
- **Protocol conformance:** All `describe` payloads, JSON-RPC messages, and `lapis-extension.json` integrity fields (per-file BLAKE3 `files`) must match `lapis-core/protocol/` (`6j` / `6k`).
- **Keep files focused:** Target ~300 lines per source/test file.

## Workflow (Planner → Worker → Auditor)
Every non-trivial change follows the Full Track workflow on `dev`:

1. **Planner (fresh session):**
   - Inspect current code, `fixtures/`, and the relevant `lapis-core/protocol/` contract.
   - Write the concrete, file-level implementation and verification plan to `.lapis/plan.json`.
   - Run `just prompt-worker` to generate the Worker handoff prompt.
   - Do **not** edit source files during planning.

2. **Worker (fresh session):**
   - Implement `.lapis/plan.json` strictly within scope.
   - Run `just verify` until all formatting, clippy, and test checks pass.
   - Record a concise summary of changed files and test results in `.lapis/change.json`.
   - Do **not** commit or push.

3. **Auditor (fresh session):**
   - Review `git diff` against `.lapis/plan.json`, `.lapis/change.json`, and this `CLAUDE.md`.
   - Run `just verify` independently.
   - Write `.lapis/audit.json` with `{ "verdict": "pass" | "fail", "findings": [...] }`.

4. **Ship (human or explicit approval only):**
   - Only when `.lapis/audit.json` has `"verdict": "pass"`, run `just ship-push "<commit message>"` to re-verify, clean `.lapis/` transient files, commit, and push to `dev`.