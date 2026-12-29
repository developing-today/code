#!/usr/bin/env bash
set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
TARGET="$SCRIPT_DIR/abi-diagnostics-test.sh"
# ABI reference: verifies `./abi-diagnostics-test.sh` against the `roc-world`
# host FFI contract (`./src/host.zig` vs `./src/roc_platform_abi.zig`, e.g.
# `roc_dbg` and `roc_init` calling conventions and ownership) implementing
# `../ABI.md` (16 `plaza_*` exports + linear `memory`, `plaza_abi_version() -> 1`).

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

# 1. Rejects unexpected arguments with exit 2 and quotes offending argument
set +e
OUT="$(bash "$TARGET" $'arg\nABI diagnostics OK' 2>&1)"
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

# 2. Fails early when ZIG is missing
set +e
OUT="$(ZIG="$TMP/no-zig" bash "$TARGET" 2>&1)"
RC=$?
set -e
[ "$RC" -eq 1 ] || {
  echo "FAIL: expected exit 1 on missing ZIG, got $RC" >&2
  exit 1
}

# 3. Stubbed Zig passes when expected diagnostics are emitted on the second invocation
COUNT_FILE="$TMP/count"
echo 0 >"$COUNT_FILE"
GOOD_ZIG="$TMP/good-zig"
cat >"$GOOD_ZIG" <<EOF
#!/bin/sh
n=\$(cat "$COUNT_FILE")
n=\$((n + 1))
echo "\$n" >"$COUNT_FILE"
if [ "\$n" -eq 1 ]; then
  exit 0
fi
cat <<'DIAG' >&2
error: roc-world host ABI mismatch for \`roc_dbg\` (runtime symbol this host defines)
declared in roc_platform_abi.zig: fn ([*]const u8, usize) callconv(.c) void
found in host.zig: fn ([*]const u8, u32) callconv(.c) void
ownership: borrows the bytes for the call only
error: roc-world host ABI mismatch for \`roc_init\` (entrypoint the Roc app provides)
declared in roc_platform_abi.zig: fn (u64) callconv(.c) *anyopaque
found in host.zig: fn (u32) callconv(.c) *anyopaque
ownership: returns an owned model box
DIAG
exit 1
EOF
chmod +x "$GOOD_ZIG"
OUT="$(ZIG="$GOOD_ZIG" bash "$TARGET" 2>&1)"
printf '%s\n' "$OUT" | grep -q "ABI diagnostics OK" || {
  echo "FAIL: expected pass message, got: $OUT" >&2
  exit 1
}

echo "PASS: test_abi_diagnostics.sh"
