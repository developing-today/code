#!/usr/bin/env bash
# Build script for WASM-4 Zig 0.16.0 fixtures and negative test binaries.
# Argument contract (#3352): takes NO arguments; any argument exits 2.
set -euo pipefail

if [[ $# -ne 0 ]]; then
  echo "usage: build.sh  (takes no arguments)" >&2
  exit 2
fi

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

compile_w4() {
  local src="$1"
  local out="$2"
  zig build-exe "$HERE/$src" \
    -target wasm32-freestanding \
    -fno-entry \
    -O ReleaseSmall \
    -fstrip \
    --export=start \
    --export=update \
    --import-memory \
    --initial-memory=65536 \
    --max-memory=65536 \
    --global-base=6560 \
    --stack 14752 \
    -femit-bin="$HERE/$out"
}

compile_w4 "beacon.zig" "beacon.wasm"
compile_w4 "counter-save.zig" "counter-save.wasm"

zig build-exe "$HERE/bad-import.zig" \
  -target wasm32-freestanding \
  -fno-entry \
  -O ReleaseSmall \
  -fstrip \
  --export=update \
  --import-memory \
  --initial-memory=65536 \
  --max-memory=65536 \
  --stack 14752 \
  -femit-bin="$HERE/bad-import.wasm"

node "$HERE/generate_negative_fixtures.mjs"
ls -lh "$HERE"/*.wasm
