#!/usr/bin/env bash
# Argument contract (#3352): takes no arguments; reject unexpected args (exit 2).
# ROC_STDIO_TARGET selects x64musl (default) or arm64musl. Stage static link pieces
# for `roc-stdio` using the local Zig 0.16.0 toolchain (completely offline).
#
# Set MUSL_PIECES=<dir> to supply pre-staged crt1.o/libc.a/libzigc.a/libcompiler_rt.a.
#
# ABI reference: builds `./host/build.zig` (`./host/src/stdio_host.zig`) into
# `targets/<target>/libhost.a` for `./platform.roc` (3-callback `roc_init`/
# `roc_update`/`roc_view` line-oriented stdio ABI, distinct from the 8-callback
# Plaza ABI v1 in `../roc-world/ABI.md`).
set -euo pipefail
if [ "$#" -gt 0 ]; then
  echo "usage: build-host.sh (takes no arguments)" >&2
  printf 'build-host.sh: usage error: unexpected argument: %q\n' "$1" >&2
  exit 2
fi

case "${ROC_STDIO_TARGET-x64musl}" in
x64musl)
  zig_target=x86_64-linux-musl
  arm64=false
  ;;
arm64musl)
  zig_target=aarch64-linux-musl
  arm64=true
  ;;
*)
  echo "build-host.sh: ROC_STDIO_TARGET must be x64musl or arm64musl" >&2
  exit 2
  ;;
esac

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$SCRIPT_DIR"

ZIG="${ZIG:-zig}"
# shellcheck source=../roc-native-archive.sh
source ../roc-native-archive.sh
TARGET_DIR="targets/${ROC_STDIO_TARGET-x64musl}"
mkdir -p "$TARGET_DIR"

if [ -n "${MUSL_PIECES:-}" ]; then
  for piece in crt1.o libc.a libzigc.a libcompiler_rt.a; do
    cp "$MUSL_PIECES/$piece" "$TARGET_DIR/$piece"
  done
else
  scratch="$(mktemp -d)"
  if [ -z "$scratch" ] || [ ! -d "$scratch" ]; then
    echo "build-host.sh: mktemp -d failed" >&2
    exit 1
  fi
  scratch="$(cd "$scratch" && pwd -P)"
  trap 'rm -rf "$scratch"' EXIT
  printf 'int main(void){return 0;}\n' >"$scratch/tiny.c"
  ZIG_GLOBAL_CACHE_DIR="$scratch/cache" ZIG_LOCAL_CACHE_DIR="$scratch/local" "$ZIG" cc \
    -s -target "$zig_target" -static-pie -fPIE "$scratch/tiny.c" -o "$scratch/tiny" >/dev/null
  for piece in crt1.o libc.a libzigc.a libcompiler_rt.a; do
    src_piece="$piece"
    if [ "$piece" = "crt1.o" ]; then
      src_piece="rcrt1.o"
    fi
    found=""
    while IFS= read -r -d '' candidate; do
      if [ -z "$found" ]; then
        found="$candidate"
      fi
    done < <(find "$scratch/cache" -type f -name "$src_piece" -print0 | LC_ALL=C sort -z)
    if [ -z "$found" ] || [ ! -f "$found" ]; then
      echo "could not stage $piece (from $src_piece; set MUSL_PIECES=<dir>)" >&2
      exit 1
    fi
    cp "$found" "$TARGET_DIR/$piece"
    if [[ $piece == *.a ]]; then roc_native_archive "$TARGET_DIR/$piece"; fi
  done
fi

(cd host && "$ZIG" build -Drelease -Darm64="$arm64")
roc_native_archive "$TARGET_DIR/libhost.a"
echo "Built $TARGET_DIR/libhost.a (and staged static musl link pieces)"
