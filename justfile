set windows-shell := ["powershell.exe", "-NoLogo", "-Command"]

# Check every dependency license is allowed, then run formatting, lints, and tests across the workspace
verify:
    just licenses
    cargo fmt --all -- --check
    cargo clippy --workspace --all-targets --locked -- -D warnings
    cargo test --workspace --locked

# Check every dependency's license against the permissive allow-list in deny.toml (needs cargo-deny)
[windows]
licenses:
    @if (-not (Get-Command cargo-deny -ErrorAction SilentlyContinue)) { Write-Error "cargo-deny not found: cargo install cargo-deny --locked"; exit 1 }; \
    cargo deny --locked check licenses; exit $LASTEXITCODE

# Check every dependency's license against the permissive allow-list in deny.toml (needs cargo-deny)
[unix]
licenses:
    #!/usr/bin/env bash
    set -euo pipefail
    command -v cargo-deny >/dev/null || { echo "cargo-deny not found: cargo install cargo-deny --locked" >&2; exit 1; }
    cargo deny --locked check licenses

# Check docs/reference against the code surface (non-blocking until P2; offline)
docs-check:
    cargo run -q --locked -p docs-check

# Stage the release tree of an extension (lapis-discord|lapis-meta-steam|lapis-p2p-friends|lapis-p2p|lapis-p2p-sync|lapis-remote-store) for a platform (windows|linux) under target/staging
[windows]
stage ext platform out="":
    @$a = @('-NoProfile','-ExecutionPolicy','Bypass','-File','packaging/stage.ps1','-Extension','{{ext}}','-Platform','{{platform}}'); \
    if ('{{out}}' -ne '') { $a += @('-Out','{{out}}') }; \
    powershell.exe @a; exit $LASTEXITCODE

# Stage the release tree of an extension (lapis-discord|lapis-meta-steam|lapis-p2p-friends|lapis-p2p|lapis-p2p-sync|lapis-remote-store) for a platform (windows|linux) under target/staging
[unix]
stage ext platform out="":
    bash packaging/stage.sh {{ext}} {{platform}} {{out}}

# Stage, pack, and verify dist/<ext>/lapis-extension-<platform>.zip (LAPIS_EXTPACK or lapis-extpack on PATH; no key needed)
[windows]
package ext platform:
    @if (@('lapis-discord','lapis-meta-steam','lapis-p2p-friends','lapis-p2p','lapis-p2p-sync','lapis-remote-store') -notcontains '{{ext}}') { Write-Error "unknown extension '{{ext}}'"; exit 1 }; \
    if (@('windows','linux') -notcontains '{{platform}}') { Write-Error "unknown platform '{{platform}}'"; exit 1 }; \
    $tool = $env:LAPIS_EXTPACK; \
    if (-not $tool) { $c = Get-Command lapis-extpack -ErrorAction SilentlyContinue; if ($c) { $tool = $c.Source } }; \
    if (-not $tool) { Write-Error "lapis-extpack not found: set LAPIS_EXTPACK or put it on PATH"; exit 1 }; \
    just stage {{ext}} {{platform}}; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; \
    Remove-Item -Force -ErrorAction SilentlyContinue "dist/{{ext}}/lapis-extension-{{platform}}.zip"; \
    & $tool pack --manifest "extensions/{{ext}}/lapis-extension.{{platform}}.json" --platform {{platform}} --root "target/staging/{{ext}}/{{platform}}" --out "dist/{{ext}}"; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; \
    & $tool verify --zip "dist/{{ext}}/lapis-extension-{{platform}}.zip" --platform {{platform}}; exit $LASTEXITCODE

# Stage, pack, and verify dist/<ext>/lapis-extension-<platform>.zip (LAPIS_EXTPACK or lapis-extpack on PATH; no key needed)
[unix]
package ext platform:
    #!/usr/bin/env bash
    set -euo pipefail
    case "{{ext}}" in lapis-discord | lapis-meta-steam | lapis-p2p-friends | lapis-p2p | lapis-p2p-sync | lapis-remote-store) ;; *) echo "unknown extension '{{ext}}'" >&2; exit 1 ;; esac
    case "{{platform}}" in windows | linux) ;; *) echo "unknown platform '{{platform}}'" >&2; exit 1 ;; esac
    tool="${LAPIS_EXTPACK:-$(command -v lapis-extpack || true)}"
    [ -n "$tool" ] || { echo "lapis-extpack not found: set LAPIS_EXTPACK or put it on PATH" >&2; exit 1; }
    just stage {{ext}} {{platform}}
    rm -f "dist/{{ext}}/lapis-extension-{{platform}}.zip"
    "$tool" pack --manifest "extensions/{{ext}}/lapis-extension.{{platform}}.json" --platform {{platform}} --root "target/staging/{{ext}}/{{platform}}" --out "dist/{{ext}}"
    "$tool" verify --zip "dist/{{ext}}/lapis-extension-{{platform}}.zip" --platform {{platform}}

# Print a ready-to-paste Worker handoff prompt from .lapis/plan.json
prompt-worker:
    @if (-not (Test-Path ".lapis/plan.json")) { Write-Error "Missing .lapis/plan.json"; exit 1 }
    @Write-Host "Implement the verified plan in .lapis/plan.json following CLAUDE.md. Run 'just verify' until green, write .lapis/change.json, and stop without committing."

# Print a ready-to-paste Auditor handoff prompt
prompt-auditor:
    @if (-not (Test-Path ".lapis/change.json")) { Write-Error "Missing .lapis/change.json"; exit 1 }
    @Write-Host "Audit git diff against .lapis/plan.json, .lapis/change.json, and CLAUDE.md. Run 'just verify' independently and write the verdict to .lapis/audit.json."

# Verify audit pass, re-run checks, clean transient .lapis files, commit, and push to dev
ship-push message:
    @if (-not (Test-Path ".lapis/audit.json")) { Write-Error "Missing .lapis/audit.json"; exit 1 }
    @$audit = Get-Content ".lapis/audit.json" -Raw | ConvertFrom-Json; \
    if ($audit.verdict -ne "pass") { Write-Error "Audit verdict is '$($audit.verdict)', refusing to ship."; exit 1 }
    just verify
    Remove-Item -Force -ErrorAction SilentlyContinue .lapis/plan.json, .lapis/change.json, .lapis/audit.json
    git add -A
    git commit -m "{{message}}"
    git push -u origin dev