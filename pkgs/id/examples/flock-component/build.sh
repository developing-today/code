#!/usr/bin/env bash
# Usage: bash build.sh (no arguments). Input is the existing flock-roc build.
# Composes the flock.wasm built from ../flock-roc/web/main.roc (../roc-web-wasm/ABI.md `web_*` ABI v1)
# with adapter.zig (verifies `web_abi_version() == 1` and bridges `roc` memory)
# and flight.wat into a Wasm Component exporting wit/world.wit (`id:flock`).
set -euo pipefail
if (( $# )); then echo 'usage: bash build.sh' >&2; exit 2; fi
cd "$(dirname "${BASH_SOURCE[0]}")"
mkdir -p target/flight
zig build-exe adapter.zig -target wasm32-freestanding -O ReleaseSafe \
    -fno-entry --export-memory --export=alloc --export=run \
    -femit-bin=target/flight/adapter.wasm
wasm-tools parse flight.wat -o target/flight/shell.wasm

# The template starts with two empty core module sections, each a section id,
# one-byte length, and the eight-byte core header. Insert both modules verbatim
# to avoid a text round trip of the Roc binary. Reject a changed template.
python3 -I - <<'PY'
from pathlib import Path

def leb(n):
    encoded = bytearray()
    while n >= 128:
        encoded.append(128 | (n & 127))
        n >>= 7
    encoded.append(n)
    return encoded

def module(path):
    data = Path(path).read_bytes()
    return b'\x01' + leb(len(data)) + data

shell = Path('target/flight/shell.wasm').read_bytes()
empty = bytes.fromhex('01 08 00 61 73 6d 01 00 00 00')
if shell[8:28] != empty * 2:
    raise SystemExit("unexpected core module headers in component template")
out = shell[:8] + module('../flock-roc/web/flock.wasm') + module('target/flight/adapter.wasm') + shell[28:]
Path('target/flight/flight.wasm').write_bytes(out)
PY
wasm-tools validate target/flight/flight.wasm
# Keep the component text for inspection. The WIT printer in wasm-tools
# 1.260 cannot project root-level record exports back into a WIT package.
wasm-tools print target/flight/flight.wasm -o target/flight/composed.wat
