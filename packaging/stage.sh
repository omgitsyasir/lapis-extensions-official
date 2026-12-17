#!/usr/bin/env bash
# Stage the release tree of one extension for one platform:
#   stage.sh <lapis-discord|lapis-meta-steam|lapis-p2p-friends|lapis-p2p|lapis-p2p-sync|lapis-remote-store> <windows|linux> [out]
set -euo pipefail

ext="${1:?usage: stage.sh <lapis-discord|lapis-meta-steam|lapis-p2p-friends|lapis-p2p|lapis-p2p-sync|lapis-remote-store> <windows|linux> [out]}"
platform="${2:?usage: stage.sh <lapis-discord|lapis-meta-steam|lapis-p2p-friends|lapis-p2p|lapis-p2p-sync|lapis-remote-store> <windows|linux> [out]}"
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
out="${3:-$root/target/staging/$ext/$platform}"

case "$ext" in lapis-discord | lapis-meta-steam | lapis-p2p-friends | lapis-p2p | lapis-p2p-sync | lapis-remote-store) ;; *) echo "unknown extension '$ext'" >&2; exit 1 ;; esac
case "$platform" in windows | linux) ;; *) echo "unknown platform '$platform'" >&2; exit 1 ;; esac
case "$(uname -s)" in
  Linux) host=linux ;;
  MINGW* | MSYS* | CYGWIN*) host=windows ;;
  *) echo "unsupported host $(uname -s)" >&2; exit 1 ;;
esac
if [ "$platform" != "$host" ]; then
  echo "cannot stage '$platform' on a $host host (cross-compiling is out of scope)" >&2
  exit 1
fi

daemon_tag=v0.1.0
if [ "$platform" = windows ]; then exe=.exe; else exe=""; fi

cd "$root"

fetch_daemon() {
  if [ "$platform" = windows ]; then asset="lapis-p2p_${daemon_tag}_windows_amd64.exe"; else asset="lapis-p2p_${daemon_tag}_linux_amd64"; fi
  local pins pinned base sums upstream cached
  pins="$(grep -F "  $asset" packaging/lapis-p2p/daemon.sha256 | grep -E "  ${asset}\$" || true)"
  [ "$(printf '%s' "$pins" | grep -c .)" = 1 ] || { echo "daemon.sha256 must have exactly one line for $asset" >&2; exit 1; }
  pinned="${pins%%  *}"
  printf '%s' "$pinned" | grep -Eq '^[0-9a-f]{64}$' || { echo "daemon.sha256: malformed hash for $asset" >&2; exit 1; }

  base="https://github.com/omgitsyasir/lapis-p2p/releases/download/$daemon_tag"
  sums="$(mktemp)"
  trap 'rm -f "$sums"' RETURN
  curl -fsSL --proto '=https' --tlsv1.2 --retry 3 -o "$sums" "$base/SHA256SUMS"
  upstream="$(grep -E "[[:space:]]\*?${asset}\$" "$sums" | awk '{print tolower($1)}' || true)"
  [ "$upstream" = "$pinned" ] || { echo "upstream SHA256SUMS disagrees with packaging/lapis-p2p/daemon.sha256" >&2; exit 1; }

  cached="target/downloads/lapis-p2p/$daemon_tag/$asset"
  mkdir -p "$(dirname "$cached")"
  if [ ! -f "$cached" ]; then
    curl -fsSL --proto '=https' --tlsv1.2 --retry 3 -o "$cached.part" "$base/$asset"
    mv "$cached.part" "$cached"
  fi
  actual="$(sha256sum "$cached" | awk '{print tolower($1)}')"
  if [ "$actual" != "$pinned" ]; then
    rm -f "$cached"
    echo "hash mismatch for $asset: expected $pinned, got $actual" >&2
    exit 1
  fi
  daemon="$cached"
}

daemon=""
if [ "$ext" = lapis-p2p ]; then
  # Fetch and verify first, so a failed stage never leaves a tree behind.
  fetch_daemon
  bin=lapis-p2p-acquire
else
  # lapis-discord, lapis-meta-steam, lapis-p2p-friends, lapis-p2p-sync and
  # lapis-remote-store: one binary named like the extension.
  bin="$ext"
fi
cargo build --release --locked -p "$ext" --bin "$bin"

case "$out" in /* | ?:*) ;; *) out="$root/$out" ;; esac
rm -rf "$out"
mkdir -p "$out/bin"
cp "target/release/$bin$exe" "$out/bin/$bin$exe"
cp LICENSE-MIT LICENSE-APACHE "$out/"
if [ -n "$daemon" ]; then
  cp "$daemon" "$out/bin/lapis-p2p$exe"
  mkdir -p "$out/LICENSES"
  cp packaging/lapis-p2p/LICENSE-MPL-2.0.txt "$out/LICENSES/lapis-p2p-MPL-2.0.txt"
  cp packaging/lapis-p2p/NOTICE "$out/LICENSES/lapis-p2p-NOTICE"
fi
if [ "$platform" = linux ]; then chmod 755 "$out"/bin/*; fi

echo "Staged $ext $platform tree at $out:"
(cd "$out" && find . -type f | sort | sed 's#^\./#  #')
