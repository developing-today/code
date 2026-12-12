#!/usr/bin/env bash
# Contract test for check-seat-scripts.sh argument/hash boundary
# (#23821) and the #19390 heal oracle (#23847): the good fixture must
# pass the oracle outright, and a tracked init-ensure.sh whose
# healthy-broker curl gate is broken must fail it.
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
# Good fixture: both files MATCH with real 64-char hashes, the #19390
# heal oracle passes, and the whole check exits 0.
bash "$script" "$tmp/tools" "$tmp/tracked" >"$tmp/out" 2>&1
grep -Eq '^MATCH init\.sh [0-9a-f]{64}$' "$tmp/out"
grep -Eq '^MATCH init-ensure\.sh [0-9a-f]{64}$' "$tmp/out"
grep -q '^TEST PASS (#19390)' "$tmp/out"
# Broken healthy-broker gate in the tracked copy: oracle must fail.
mkdir -p "$tmp/broken"
cp "$tmp/tracked/init.sh" "$tmp/broken/"
sed 's/"serving":true/"serving":false/' "$tmp/tracked/init-ensure.sh" >"$tmp/broken/init-ensure.sh"
cp "$tmp/broken/init.sh" "$tmp/broken/init-ensure.sh" "$tmp/tools/"
status=0
bash "$script" "$tmp/tools" "$tmp/broken" >"$tmp/out" 2>&1 || status=$?
if [[ $status -ne 1 ]]; then
  echo "unexpected status $status (want 1): broken heal gate" >&2
  cat "$tmp/out" >&2
  exit 1
fi
grep -q '^TEST FAIL (#19390)' "$tmp/out"
cp "$tmp/tracked/init.sh" "$tmp/tracked/init-ensure.sh" "$tmp/tools/"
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
