param(
    [Parameter(Mandatory)][ValidateSet('lapis-acquire-depot', 'lapis-discord', 'lapis-meta-steam', 'lapis-remote-store')][string]$Extension,
    [Parameter(Mandatory)][ValidateSet('windows', 'linux')][string]$Platform,
    [string]$Out
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$onWindows = ($env:OS -eq 'Windows_NT')
$host_platform = if ($onWindows) { 'windows' } else { 'linux' }
if ($Platform -ne $host_platform) {
    Write-Error "cannot stage '$Platform' on a $host_platform host (cross-compiling is out of scope)"
    exit 1
}

$exeSuffix = if ($Platform -eq 'windows') { '.exe' } else { '' }

Push-Location $root
try {
    $bins = @($Extension)

    cargo build --release --locked -p $Extension --bin $bins[0]
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed ($LASTEXITCODE)" }

    if (-not $Out) { $Out = Join-Path $root "target/staging/$Extension/$Platform" }
    elseif (-not [System.IO.Path]::IsPathRooted($Out)) { $Out = Join-Path $root $Out }
    if (Test-Path $Out) { Remove-Item -Recurse -Force $Out }
    New-Item -ItemType Directory -Force (Join-Path $Out 'bin') | Out-Null

    Copy-Item (Join-Path $root "target/release/$($bins[0])$exeSuffix") (Join-Path $Out "bin/$($bins[0])$exeSuffix")
    if ($Extension -eq 'lapis-acquire-depot') {
        # GPL-2.0-only: links the GPL steam-depot-downloader-mod crate.
        Copy-Item (Join-Path $root 'extensions/lapis-acquire-depot/LICENSE') (Join-Path $Out 'LICENSE')
    }
    else {
        Copy-Item (Join-Path $root 'LICENSE-MIT') $Out
        Copy-Item (Join-Path $root 'LICENSE-APACHE') $Out
    }

    Write-Host "Staged $Extension $Platform tree at ${Out}:"
    Get-ChildItem -Recurse -File $Out | ForEach-Object { Write-Host ('  ' + $_.FullName.Substring($Out.Length + 1)) }
}
finally {
    Pop-Location
}
