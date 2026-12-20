#!/usr/bin/env bash
# Stage the release tree of one extension for one platform:
#   stage.sh <lapis-discord|lapis-meta-steam|lapis-remote-store> <windows|linux> [out]
set -euo pipefail

ext="${1:?usage: stage.sh <lapis-acquire-depot|lapis-discord|lapis-meta-steam|lapis-remote-store> <windows|linux> [out]}"
platform="${2:?usage: stage.sh <lapis-acquire-depot|lapis-discord|lapis-meta-steam|lapis-remote-store> <windows|linux> [out]}"
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
out="${3:-$root/target/staging/$ext/$platform}"

case "$ext" in lapis-acquire-depot | lapis-discord | lapis-meta-steam | lapis-remote-store) ;; *) echo "unknown extension '$ext'" >&2; exit 1 ;; esac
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

if [ "$platform" = windows ]; then exe=.exe; else exe=""; fi

cd "$root"

# lapis-discord, lapis-meta-steam and lapis-remote-store: one binary named like the extension.
bin="$ext"
cargo build --release --locked -p "$ext" --bin "$bin"

case "$out" in /* | ?:*) ;; *) out="$root/$out" ;; esac
rm -rf "$out"
mkdir -p "$out/bin"
cp "target/release/$bin$exe" "$out/bin/$bin$exe"
if [ "$ext" = lapis-acquire-depot ]; then
  # GPL-2.0-only: links the GPL steam-depot-downloader-mod crate.
  cp "extensions/lapis-acquire-depot/LICENSE" "$out/LICENSE"
else
  cp LICENSE-MIT LICENSE-APACHE "$out/"
fi
if [ "$platform" = linux ]; then chmod 755 "$out"/bin/*; fi

echo "Staged $ext $platform tree at $out:"
(cd "$out" && find . -type f | sort | sed 's#^\./#  #')
