param(
    [Parameter(Mandatory)][ValidateSet('lapis-discord', 'lapis-meta-steam', 'lapis-p2p-friends', 'lapis-p2p', 'lapis-p2p-sync', 'lapis-remote-store')][string]$Extension,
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

$DaemonTag = 'v0.1.0'
$exeSuffix = if ($Platform -eq 'windows') { '.exe' } else { '' }

function Get-DaemonBinary {
    $asset = if ($Platform -eq 'windows') { "lapis-p2p_${DaemonTag}_windows_amd64.exe" } else { "lapis-p2p_${DaemonTag}_linux_amd64" }
    $pinFile = Join-Path $root 'packaging/lapis-p2p/daemon.sha256'
    $pins = @(Get-Content $pinFile | Where-Object { $_ -match "  $([regex]::Escape($asset))$" })
    if ($pins.Count -ne 1) { throw "daemon.sha256 must have exactly one line for $asset" }
    $pinned = ($pins[0] -split '  ')[0]
    if ($pinned -cnotmatch '^[0-9a-f]{64}$') { throw "daemon.sha256: malformed hash for $asset" }

    $ProgressPreference = 'SilentlyContinue'
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
    $base = "https://github.com/omgitsyasir/lapis-p2p/releases/download/$DaemonTag"

    $sums = Join-Path ([System.IO.Path]::GetTempPath()) ("SHA256SUMS." + [guid]::NewGuid().ToString('N'))
    try {
        Invoke-WebRequest -UseBasicParsing -Uri "$base/SHA256SUMS" -OutFile $sums
        $upstream = @(Get-Content $sums | Where-Object { $_ -match "\s\*?$([regex]::Escape($asset))$" })
    }
    finally { Remove-Item -Force -ErrorAction SilentlyContinue $sums }
    if ($upstream.Count -ne 1 -or (($upstream[0] -split '\s+')[0]).ToLowerInvariant() -ne $pinned) {
        throw 'upstream SHA256SUMS disagrees with packaging/lapis-p2p/daemon.sha256'
    }

    $cacheDir = Join-Path $root "target/downloads/lapis-p2p/$DaemonTag"
    New-Item -ItemType Directory -Force $cacheDir | Out-Null
    $cached = Join-Path $cacheDir $asset
    if (-not (Test-Path $cached)) {
        Invoke-WebRequest -UseBasicParsing -Uri "$base/$asset" -OutFile "$cached.part"
        Move-Item "$cached.part" $cached
    }
    $sha = [System.Security.Cryptography.SHA256]::Create()
    $stream = [System.IO.File]::OpenRead($cached)
    try { $actual = ([BitConverter]::ToString($sha.ComputeHash($stream)) -replace '-', '').ToLowerInvariant() }
    finally { $stream.Dispose(); $sha.Dispose() }
    if ($actual -ne $pinned) {
        Remove-Item -Force $cached
        throw "hash mismatch for ${asset}: expected $pinned, got $actual"
    }
    return $cached
}

Push-Location $root
try {
    $daemon = $null
    switch ($Extension) {
        'lapis-p2p' {
            # Fetch and verify first, so a failed stage never leaves a tree behind.
            $daemon = Get-DaemonBinary
            $bins = @('lapis-p2p-acquire')
        }
        'lapis-discord' { $bins = @('lapis-discord') }
        'lapis-meta-steam' { $bins = @('lapis-meta-steam') }
        'lapis-p2p-friends' { $bins = @('lapis-p2p-friends') }
        'lapis-p2p-sync' { $bins = @('lapis-p2p-sync') }
        'lapis-remote-store' { $bins = @('lapis-remote-store') }
    }

    cargo build --release --locked -p $Extension --bin $bins[0]
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed ($LASTEXITCODE)" }

    if (-not $Out) { $Out = Join-Path $root "target/staging/$Extension/$Platform" }
    elseif (-not [System.IO.Path]::IsPathRooted($Out)) { $Out = Join-Path $root $Out }
    if (Test-Path $Out) { Remove-Item -Recurse -Force $Out }
    New-Item -ItemType Directory -Force (Join-Path $Out 'bin') | Out-Null

    Copy-Item (Join-Path $root "target/release/$($bins[0])$exeSuffix") (Join-Path $Out "bin/$($bins[0])$exeSuffix")
    Copy-Item (Join-Path $root 'LICENSE-MIT') $Out
    Copy-Item (Join-Path $root 'LICENSE-APACHE') $Out
    if ($daemon) {
        Copy-Item $daemon (Join-Path $Out "bin/lapis-p2p$exeSuffix")
        New-Item -ItemType Directory -Force (Join-Path $Out 'LICENSES') | Out-Null
        Copy-Item (Join-Path $root 'packaging/lapis-p2p/LICENSE-MPL-2.0.txt') (Join-Path $Out 'LICENSES/lapis-p2p-MPL-2.0.txt')
        Copy-Item (Join-Path $root 'packaging/lapis-p2p/NOTICE') (Join-Path $Out 'LICENSES/lapis-p2p-NOTICE')
    }

    Write-Host "Staged $Extension $Platform tree at ${Out}:"
    Get-ChildItem -Recurse -File $Out | ForEach-Object { Write-Host ('  ' + $_.FullName.Substring($Out.Length + 1)) }
}
finally {
    Pop-Location
}
