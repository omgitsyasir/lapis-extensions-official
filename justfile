set windows-shell := ["powershell.exe", "-NoLogo", "-Command"]

# Run formatting, lints, and tests across the workspace
verify:
    @if ((Get-ChildItem -Path extensions, shared -Filter Cargo.toml -Recurse -ErrorAction SilentlyContinue).Count -gt 0) { \
        cargo fmt --all -- --check; \
        cargo clippy --workspace --all-targets -- -D warnings; \
        cargo test --workspace; \
    } else { \
        Write-Host "No workspace crates yet — scaffold check OK."; \
    }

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