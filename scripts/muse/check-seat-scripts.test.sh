#!/usr/bin/env bash
# Contract test for check-seat-scripts.sh argument/hash boundary
# (#23821). Note: the script's #19390 heal oracle is red on main for an
# unrelated stale grep (SB_SOCK gate changed shape); this test asserts
# the boundary behavior and MATCH/HASH lines, not the oracle verdict.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
script="$here/check-seat-scripts.sh"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/tools" "$tmp/tracked" "$tmp/bin"
cp "$here/init.sh" "$here/init-ensure.sh" "$tmp/tracked/"
cp "$tmp/tracked/init.sh" "$tmp/tracked/init-ensure.sh" "$tmp/tools/"
expect_usage() {
  local label="$1"
  shift
  local status=0
  bash "$script" "$@" >"$tmp/out" 2>&1 || status=$?
  if [[ $status -ne 2 ]]; then
    echo "unexpected status $status (want 2): $label" >&2
    cat "$tmp/out" >&2
    exit 1
  fi
}
expect_usage 'extra argument' "$tmp/tools" "$tmp/tracked" EXTRA-JUNK
expect_usage 'empty tools dir' '' "$tmp/tracked"
expect_usage 'empty tracked dir' "$tmp/tools" ''
expect_usage 'option-like' --help "$tmp/tracked"
# Good fixture: both files MATCH with real 64-char hashes.
bash "$script" "$tmp/tools" "$tmp/tracked" >"$tmp/out" 2>&1 || true
grep -Eq '^MATCH init\.sh [0-9a-f]{64}$' "$tmp/out"
grep -Eq '^MATCH init-ensure\.sh [0-9a-f]{64}$' "$tmp/out"
# Failing sha256sum must HASH FAIL, never MATCH on empty strings.
printf '#!/bin/sh\nexit 1\n' >"$tmp/bin/sha256sum"
chmod +x "$tmp/bin/sha256sum"
PATH="$tmp/bin:$PATH" bash "$script" "$tmp/tools" "$tmp/tracked" >"$tmp/out" 2>&1 || true
grep -q '^HASH FAIL init\.sh' "$tmp/out"
if grep -q '^MATCH' "$tmp/out"; then
  echo 'unexpected MATCH with failing sha256sum' >&2
  exit 1
fi
echo 'check-seat-scripts tests passed'
