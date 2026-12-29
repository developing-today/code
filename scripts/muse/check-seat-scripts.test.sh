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
cp "$here/init.sh" "$here/init-ensure.sh" "$here/nix-keeper-check.py" "$tmp/tracked/"
cp "$tmp/tracked/init.sh" "$tmp/tracked/init-ensure.sh" "$tmp/tracked/nix-keeper-check.py" "$tmp/tools/"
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
# Good fixture: all files MATCH with real 64-char hashes, the #19390
# heal oracle passes, and the whole check exits 0.
if ! bash "$script" "$tmp/tools" "$tmp/tracked" >"$tmp/out" 2>&1; then
  echo 'unexpected failure: good fixture' >&2
  cat "$tmp/out" >&2
  exit 1
fi
grep -Eq '^MATCH init\.sh [0-9a-f]{64}$' "$tmp/out"
grep -Eq '^MATCH init-ensure\.sh [0-9a-f]{64}$' "$tmp/out"
grep -q '^TEST PASS (#19390)' "$tmp/out"
# The newly tracked Nix keeper checker is part of the installed-copy
# contract: a drift in that file must fail even when the shell scripts match.
cp "$tmp/tracked/nix-keeper-check.py" "$tmp/nix-keeper-check.py"
printf '\n# intentional test drift\n' >>"$tmp/nix-keeper-check.py"
cp "$tmp/nix-keeper-check.py" "$tmp/tools/nix-keeper-check.py"
status=0
bash "$script" "$tmp/tools" "$tmp/tracked" >"$tmp/out" 2>&1 || status=$?
if [[ $status -ne 1 ]]; then
  echo "unexpected status $status (want 1): Nix keeper checker drift" >&2
  cat "$tmp/out" >&2
  exit 1
fi
grep -q '^DRIFT nix-keeper-check\.py ' "$tmp/out"
if grep -q '^MATCH nix-keeper-check\.py ' "$tmp/out"; then
  echo 'unexpected MATCH with drifted Nix keeper checker' >&2
  cat "$tmp/out" >&2
  exit 1
fi
cp "$tmp/tracked/nix-keeper-check.py" "$tmp/tools/nix-keeper-check.py"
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
# #24009: symlink-decoy regression. With no explicit TRACKED_DIR, a
# symlinked checker must compare against its real tracked tree, not
# decoy init.sh/init-ensure.sh beside the link (which match tools).
mkdir -p "$tmp/decoy"
printf 'decoy-init\n' >"$tmp/decoy/init.sh"
printf 'decoy-ensure\n' >"$tmp/decoy/init-ensure.sh"
cp "$tmp/decoy/init.sh" "$tmp/decoy/init-ensure.sh" "$here/nix-keeper-check.py" "$tmp/tools/"
ln -s "$script" "$tmp/decoy/check-seat-scripts.sh"
status=0
bash "$tmp/decoy/check-seat-scripts.sh" "$tmp/tools" >"$tmp/out" 2>&1 || status=$?
if [[ $status -eq 0 ]]; then
  echo "unexpected success: symlinked checker certified decoy tree (#24009)" >&2
  cat "$tmp/out" >&2
  exit 1
fi
grep -q '^DRIFT init\.sh' "$tmp/out"
if grep -Eq '^MATCH (init\.sh|init-ensure\.sh) ' "$tmp/out"; then
  echo 'unexpected MATCH against decoy tracked tree (#24009)' >&2
  cat "$tmp/out" >&2
  exit 1
fi
# #24218: empty-output mktemp must fail the heal oracle by name, never
# derive /heal-function.sh from an empty tmp dir.
cp "$tmp/tracked/init.sh" "$tmp/tracked/init-ensure.sh" "$tmp/tools/"
mkdir -p "$tmp/emptybin"
printf '#!/bin/sh\nexit 0\n' >"$tmp/emptybin/mktemp"
chmod +x "$tmp/emptybin/mktemp"
status=0
PATH="$tmp/emptybin:$PATH" bash "$script" "$tmp/tools" "$tmp/tracked" >"$tmp/out" 2>&1 || status=$?
if [[ $status -ne 1 ]]; then
  echo "unexpected status $status (want 1): empty mktemp" >&2
  cat "$tmp/out" >&2
  exit 1
fi
grep -q 'TEST FAIL (#19390): mktemp failed to create heal-oracle temp dir' "$tmp/out"
if grep -q '^TEST PASS' "$tmp/out"; then
  echo 'unexpected TEST PASS with empty mktemp' >&2
  exit 1
fi
# #24218: init.sh and handoff/deploy.sh mktemp sites carry the same
# named fail-closed guards (whole-script runs are not fixture-safe).
grep -Fq 'LAT_TMP=$(mktemp -d) || LAT_TMP=""' "$here/init.sh"
grep -Fq 'SS_TMP=$(mktemp) || SS_TMP=""' "$here/init.sh"
grep -Fq 'mktemp could not create log temp file' "$here/init.sh"
grep -Fq 'DEPLOY_LOG="$(mktemp)" || DEPLOY_LOG=""' "$here/handoff/deploy.sh"
grep -Fq 'handoff deploy: mktemp failed to create deploy log temp file' "$here/handoff/deploy.sh"
echo 'check-seat-scripts tests passed'
