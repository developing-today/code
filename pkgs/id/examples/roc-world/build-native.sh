#!/usr/bin/env bash
# Argument contract (#3352): takes no arguments; reject unexpected args (exit 2).
# ABI reference: builds native `x64musl` `targets/x64musl/libhost.a` from
# `./host/src/native_worker.zig` (via `./host/build.zig`) for `./platform.roc`,
# pairing with `./ABI.md` (Plaza ABI v1, `plaza_abi_version() -> 1`).
set -euo pipefail
if [ "$#" -gt 0 ]; then
  echo "usage: build-native.sh (takes no arguments)" >&2
  printf 'build-native.sh: usage error: unexpected argument: %q\n' "$1" >&2
  exit 2
fi
cd "$(dirname "${BASH_SOURCE[0]}")"
ZIG="${ZIG:-zig}"
if ! command -v "$ZIG" >/dev/null 2>&1; then
  printf 'build-native.sh: required Zig compiler not found: %q\n' "$ZIG" >&2
  exit 1
fi
if [ ! -f "host/src/native_worker.zig" ]; then
  echo "build-native.sh: missing host/src/native_worker.zig" >&2
  exit 1
fi
# shellcheck source=../roc-native-archive.sh
source ../roc-native-archive.sh
TARGET_DIR="targets/x64musl"
PIECES=(crt1.o libc.a libzigc.a libcompiler_rt.a)
if [ -n "${MUSL_PIECES:-}" ]; then
  if [ ! -d "$MUSL_PIECES" ]; then
    printf 'build-native.sh: MUSL_PIECES is not an existing directory: %q\n' "$MUSL_PIECES" >&2
    exit 1
  fi
  for piece in "${PIECES[@]}"; do
    if [ ! -f "$MUSL_PIECES/$piece" ]; then
      printf 'build-native.sh: missing %s in MUSL_PIECES (%q)\n' "$piece" "$MUSL_PIECES" >&2
      exit 1
    fi
  done
fi
mkdir -p "$TARGET_DIR"

# Stages the static musl link pieces roc needs for x64musl targets, all
# produced by the local zig toolchain — nothing is downloaded. The pieces
# land in targets/x64musl/ (gitignored except libhost.a) and a fresh build
# of libhost.a follows, so `roc build --target=x64musl` works offline.
#
# With MUSL_PIECES=<dir> the four pieces are taken directly from there without
# running a throwaway `zig cc` compile.
if [ -n "${MUSL_PIECES:-}" ]; then
  for piece in "${PIECES[@]}"; do
    cp "$MUSL_PIECES/$piece" "$TARGET_DIR/$piece"
  done
else
  scratch="$(mktemp -d)"
  if [ -z "$scratch" ] || [ ! -d "$scratch" ]; then
    echo "build-native.sh: mktemp -d failed" >&2
    exit 1
  fi
  trap 'rm -rf "$scratch"' EXIT
  printf 'int main(){return 0;}\n' >"$scratch/tiny.c"
  # Exclude scratch-dependent DWARF paths in the generated musl pieces.
  ZIG_GLOBAL_CACHE_DIR="$scratch/cache" "$ZIG" cc \
    -s -target x86_64-linux-musl -static "$scratch/tiny.c" -o "$scratch/tiny" >/dev/null
  for piece in "${PIECES[@]}"; do
    found="$(find "$scratch/cache" -name "$piece" -type f | head -1)"
    if [ -z "$found" ]; then
      echo "could not stage $piece (set MUSL_PIECES to a directory with the four pieces)" >&2
      exit 1
    fi
    cp "$found" "$TARGET_DIR/$piece"
    if [[ $piece == *.a ]]; then roc_native_archive "$TARGET_DIR/$piece"; fi
  done
fi

"$ZIG" build-lib -O ReleaseSmall -target x86_64-linux-musl -lc --name host -static \
  host/src/native_worker.zig -femit-bin="$TARGET_DIR/libhost.a"
if [ ! -s "$TARGET_DIR/libhost.a" ]; then
  echo "build-native.sh: expected non-empty $TARGET_DIR/libhost.a after zig build-lib" >&2
  exit 1
fi
roc_native_archive "$TARGET_DIR/libhost.a"
echo "Built $TARGET_DIR/libhost.a (and the musl link pieces beside it)"
