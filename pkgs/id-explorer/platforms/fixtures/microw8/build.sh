#!/usr/bin/env bash
# Build script for MicroW8 Zig 0.16.0 fixtures and negative test binaries.
# Argument contract (#3352): takes NO arguments; any argument exits 2.
set -euo pipefail

if [[ $# -ne 0 ]]; then
  echo "usage: build.sh  (takes no arguments)" >&2
  exit 2
fi

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

zig build-exe "${HERE}/src/beacon.zig" \
  -target wasm32-freestanding \
  -fno-entry \
  -O ReleaseSmall \
  -fstrip \
  --export=start \
  --export=upd \
  --import-memory \
  --initial-memory=262144 \
  --max-memory=262144 \
  --global-base=81920 \
  --stack 16384 \
  -femit-bin="${HERE}/beacon.wasm"

zig build-exe "${HERE}/src/bad-import.zig" \
  -target wasm32-freestanding \
  -fno-entry \
  -O ReleaseSmall \
  -fstrip \
  --export=upd \
  --import-memory \
  --initial-memory=262144 \
  --max-memory=262144 \
  --global-base=81920 \
  --stack 16384 \
  -femit-bin="${HERE}/bad-import.wasm"

node "${HERE}/generate_negative_fixtures.mjs"
ls -lh "${HERE}"/*.wasm "${HERE}"/*.uw8
