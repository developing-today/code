#!/usr/bin/env bash
# Stage the static x86_64-linux-musl link pieces and build `targets/x64musl/libhost.a`
# for `roc-stdio` using the local Zig 0.16.0 toolchain (completely offline).
#
# Set MUSL_PIECES=<dir> to supply pre-staged crt1.o/libc.a/libzigc.a/libcompiler_rt.a.
#
# ABI reference: builds `./host/build.zig` (`./host/src/stdio_host.zig`) into
# `targets/x64musl/libhost.a` for `./platform.roc` (3-callback `roc_init`/
# `roc_update`/`roc_view` line-oriented stdio ABI, distinct from the 8-callback
# Plaza ABI v1 in `../roc-world/ABI.md`).
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$SCRIPT_DIR"

ZIG="${ZIG:-zig}"
# shellcheck source=../roc-native-archive.sh
source ../roc-native-archive.sh
TARGET_DIR="targets/x64musl"
mkdir -p "$TARGET_DIR"

if [ -n "${MUSL_PIECES:-}" ]; then
  for piece in crt1.o libc.a libzigc.a libcompiler_rt.a; do
    cp "$MUSL_PIECES/$piece" "$TARGET_DIR/$piece"
  done
else
  scratch="$(mktemp -d)"
  trap 'rm -rf "$scratch"' EXIT
  printf 'int main(void){return 0;}\n' >"$scratch/tiny.c"
  zig_link_out="$("$ZIG" cc -v -s -target x86_64-linux-musl -static-pie -fPIE "$scratch/tiny.c" -o "$scratch/tiny" 2>&1)"
  for piece in crt1.o libc.a libzigc.a libcompiler_rt.a; do
    src_piece="$piece"
    if [ "$piece" = "crt1.o" ]; then
      src_piece="rcrt1.o"
    fi
    found="$(printf '%s\n' "$zig_link_out" | tr ' \t' '\n' | grep "/${src_piece}\$" | head -1 || true)"
    if [ -z "$found" ] || [ ! -f "$found" ]; then
      echo "could not stage $piece (from $src_piece) from zig cc -v output (set MUSL_PIECES=<dir>)" >&2
      exit 1
    fi
    cp "$found" "$TARGET_DIR/$piece"
    if [[ $piece == *.a ]]; then roc_native_archive "$TARGET_DIR/$piece"; fi
  done
fi

(cd host && "$ZIG" build -Drelease)
roc_native_archive "$TARGET_DIR/libhost.a"
echo "Built $TARGET_DIR/libhost.a (and staged static musl link pieces)"
