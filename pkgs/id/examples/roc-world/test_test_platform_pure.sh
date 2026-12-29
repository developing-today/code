#!/usr/bin/env bash
set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
TARGET="$SCRIPT_DIR/test-platform-pure.sh"
# ABI reference: tests CLI/preflight guards of `./test-platform-pure.sh`, which
# builds and validates `./platform-pure.roc` against `./ABI.md` (Plaza ABI v1,
# `plaza_abi_version() -> 1`, 16 `plaza_*` exports + linear `memory`).

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

# 1. Rejects unexpected arguments with exit 2 and quotes newlines safely
set +e
OUT="$(bash "$TARGET" $'bad\nPASS' 2>&1)"
RC=$?
set -e
[ "$RC" -eq 2 ] || {
  echo "FAIL: expected exit 2 on extra arg, got $RC" >&2
  exit 1
}
printf '%s\n' "$OUT" | grep -q "unexpected argument" || {
  echo "FAIL: missing offender message: $OUT" >&2
  exit 1
}

# 2. Fails during preflight when ROC or WASM_OPT or WASM_TOOLS or NODE is missing
STUB="$TMP/ok-tool"
printf '#!/bin/sh\nexit 0\n' >"$STUB"
chmod +x "$STUB"

for var in ROC WASM_OPT WASM_TOOLS NODE; do
  set +e
  OUT="$(ROC="$STUB" WASM_OPT="$STUB" WASM_TOOLS="$STUB" NODE="$STUB" env "${var}=$TMP/missing-${var}" bash "$TARGET" 2>&1)"
  RC=$?
  set -e
  [ "$RC" -eq 1 ] || {
    echo "FAIL: expected exit 1 when $var is missing, got $RC" >&2
    exit 1
  }
  printf '%s\n' "$OUT" | grep -q "required tool not found" || {
    echo "FAIL: missing tool diagnostic for $var: $OUT" >&2
    exit 1
  }
done

echo "PASS: test_test_platform_pure.sh"
