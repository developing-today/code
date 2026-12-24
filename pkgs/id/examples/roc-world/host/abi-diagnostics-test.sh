#!/usr/bin/env bash
# Usage: abi-diagnostics-test.sh takes no arguments.
# Proves that a mis-signed ABI symbol stops the roc-world host build with
# the structured diagnostic from src/host.zig (#26084), naming the symbol,
# both signatures and the ownership rule, instead of a bare linker error.
# ABI reference: exercises the `../platform.roc` host glue (`./src/host.zig`,
# `./src/roc_platform_abi.zig`) implementing `../ABI.md` (Plaza ABI v1,
# 16 `plaza_*` exports + linear `memory`, `plaza_abi_version() -> 1`).
set -euo pipefail
if [[ $# -ne 0 ]]; then
  echo "Usage: abi-diagnostics-test.sh (takes no arguments)" >&2
  printf 'abi-diagnostics-test.sh: usage error: unexpected argument: %q\n' "$1" >&2
  exit 2
fi
cd "$(dirname "${BASH_SOURCE[0]}")"
ZIG="${ZIG:-zig}"
if ! command -v "$ZIG" >/dev/null 2>&1; then
  printf 'abi-diagnostics-test.sh: required Zig compiler not found: %q\n' "$ZIG" >&2
  exit 1
fi
for src in src/roc_platform_abi.zig src/host.zig; do
  if [ ! -f "$src" ]; then
    printf 'abi-diagnostics-test.sh: missing required source file: %s\n' "$src" >&2
    exit 1
  fi
done
work="$(mktemp -d)"
if [ -z "$work" ] || [ ! -d "$work" ]; then
  echo "abi-diagnostics-test.sh: mktemp -d failed" >&2
  exit 1
fi
trap 'rm -rf "$work"' EXIT
cp src/roc_platform_abi.zig "$work/"

# The unchanged host passes the check.
cp src/host.zig "$work/host.zig"
"$ZIG" build-obj -target wasm32-freestanding -fno-emit-bin "$work/host.zig"

# One host-defined runtime symbol and one entrypoint expectation, mis-signed.
sed -e 's/^fn hostDbg(_: \[\*\]const u8, _: usize)/fn hostDbg(_: [*]const u8, _: u32)/' \
  -e 's/const roc_init = fn (u64) callconv/const roc_init = fn (u32) callconv/' \
  src/host.zig >"$work/host.zig"
if cmp -s src/host.zig "$work/host.zig" || [[ "$(diff src/host.zig "$work/host.zig" | grep -c '^>')" -ne 2 ]]; then
  echo "FAIL: the test could not mis-sign roc_dbg and roc_init; update the sed patterns" >&2
  exit 1
fi
if "$ZIG" build-obj -target wasm32-freestanding -fno-emit-bin "$work/host.zig" >"$work/out" 2>&1; then
  echo "FAIL: a mis-signed host compiled" >&2
  exit 1
fi
for want in \
  'roc-world host ABI mismatch for `roc_dbg` (runtime symbol this host defines)' \
  'roc-world host ABI mismatch for `roc_init` (entrypoint the Roc app provides)' \
  'declared in roc_platform_abi.zig:' \
  'found in host.zig:' \
  'u32' \
  'ownership: borrows the bytes for the call only' \
  'ownership: returns an owned model box'; do
  if ! grep -qF -- "$want" "$work/out"; then
    echo "FAIL: the diagnostic is missing: $want" >&2
    cat "$work/out" >&2
    exit 1
  fi
done
if grep -qF 'roc_update' "$work/out"; then
  echo "FAIL: the diagnostic names a symbol that still matches" >&2
  cat "$work/out" >&2
  exit 1
fi
echo "ABI diagnostics OK: roc_dbg and roc_init mismatches are named with both signatures"
