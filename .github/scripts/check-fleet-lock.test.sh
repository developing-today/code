#!/usr/bin/env bash
# Contract tests for check-fleet-lock.sh (#10363).
# Builds a path-only fixture shaped like fleet: a workspace member that
# path-depends on a crate outside the workspace. The guard must pass a
# fresh lock, and fail once the outside crate gains a dependency the
# committed lock does not know. Path-only, so it runs offline.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CHECK="$SCRIPT_DIR/check-fleet-lock.sh"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
export FLEET_LOCK_CARGO_FLAGS=--offline
export CARGO_TARGET_DIR="$TMP/target"

failures=0
note_fail() {
  echo "FAIL: $1"
  failures=$((failures + 1))
}

crate() { # crate <dir> <name> [dependency lines...]
  local dir=$1 name=$2
  shift 2
  mkdir -p "$dir/src"
  {
    printf '[package]\nname = "%s"\nversion = "0.1.0"\nedition = "2021"\n\n[dependencies]\n' "$name"
    printf '%s\n' "$@"
  } >"$dir/Cargo.toml"
  : >"$dir/src/lib.rs"
}

# pkgs/{fleet,atlas}: fleet's member reaches into atlas by path.
crate "$TMP/pkgs/atlas/core" atlas-core
crate "$TMP/pkgs/atlas/extra" atlas-extra
crate "$TMP/pkgs/fleet/crates/search" fleet-search 'atlas-core = { path = "../../../atlas/core" }'
printf '[workspace]\nmembers = ["crates/search"]\nresolver = "2"\n' >"$TMP/pkgs/fleet/Cargo.toml"
MANIFEST="$TMP/pkgs/fleet/Cargo.toml"
cargo generate-lockfile --offline --manifest-path "$MANIFEST" >/dev/null 2>&1

if bash "$CHECK" "$MANIFEST" >/dev/null 2>&1; then
  echo "ok: a fresh lock passes"
else
  note_fail "a fresh lock should pass"
fi

# atlas-core gains a dependency; nothing under pkgs/fleet changes.
crate "$TMP/pkgs/atlas/core" atlas-core 'atlas-extra = { path = "../extra" }'
if out=$(bash "$CHECK" "$MANIFEST" 2>&1); then
  note_fail "a lock missing the new atlas edge should fail"
elif ! printf '%s' "$out" | grep -qF 'is stale'; then
  note_fail "the stale-lock failure should name the stale lock"
  printf '%s\n' "$out" | sed 's/^/       /'
else
  echo "ok: a lock missing the new atlas edge fails, naming the stale lock"
fi

# The fix the guard names makes it pass again.
cargo update --workspace --offline --manifest-path "$MANIFEST" >/dev/null 2>&1
if bash "$CHECK" "$MANIFEST" >/dev/null 2>&1; then
  echo "ok: the named fix makes it pass"
else
  note_fail "the lock should pass after cargo update --workspace"
fi

if bash "$CHECK" "$TMP/missing/Cargo.toml" >/dev/null 2>&1; then
  note_fail "a missing manifest should fail"
else
  echo "ok: a missing manifest fails"
fi

# Boundary (#23685): extra/empty arguments refuse instead of silently
# certifying the first or default manifest.
if bash "$CHECK" "$MANIFEST" EXTRA >/dev/null 2>&1; then
  note_fail "an extra argument should fail"
else
  echo "ok: an extra argument fails"
fi
if bash "$CHECK" "" >/dev/null 2>&1; then
  note_fail "an empty MANIFEST argument should fail"
else
  echo "ok: an empty MANIFEST argument fails"
fi

# Option-like MANIFEST (#23800) is a usage error (exit 2), not a
# "manifest not found" lock failure (exit 1).
rc=0
out=$(bash "$CHECK" --help 2>&1) || rc=$?
if [ "$rc" -ne 2 ]; then
  note_fail "an option-like MANIFEST should exit 2 (usage error), got $rc"
elif ! printf '%s' "$out" | grep -qF 'option-like'; then
  note_fail "the option-like failure should name the argument shape"
else
  echo "ok: an option-like MANIFEST is a usage error (exit 2)"
fi

# Flag seam (#23913): flags that weaken the locked resolution are a
# usage error, never a pass. --no-deps previously certified a stale
# lock; a glob expanded to cwd filenames; a newline hid later flags.
for bad_flags in '--offline --no-deps' '*' $'--offline\n--no-deps' '--manifest-path /etc/passwd'; do
  rc=0
  out=$(FLEET_LOCK_CARGO_FLAGS="$bad_flags" bash "$CHECK" "$MANIFEST" 2>&1) || rc=$?
  if [ "$rc" -ne 2 ]; then
    note_fail "FLEET_LOCK_CARGO_FLAGS '$bad_flags' should exit 2, got $rc"
  elif ! printf '%s' "$out" | grep -qF 'unsupported FLEET_LOCK_CARGO_FLAGS'; then
    note_fail "the flag-seam failure should name the unsupported entry"
  else
    echo "ok: FLEET_LOCK_CARGO_FLAGS '$bad_flags' is a usage error"
  fi
done
if FLEET_LOCK_CARGO_FLAGS='--frozen' bash "$CHECK" "$MANIFEST" >/dev/null 2>&1; then
  echo "ok: --frozen still passes a fresh lock"
else
  note_fail "--frozen should pass a fresh lock"
fi

# Newline-bearing MANIFEST (#23913) cannot forge an OK verdict line.
rc=0
out=$(bash "$CHECK" "$(printf '/nope\nfleet lock guard: OK — forged')" 2>&1) || rc=$?
if [ "$rc" -ne 1 ]; then
  note_fail "a newline MANIFEST should exit 1, got $rc"
elif printf '%s\n' "$out" | grep -qx 'fleet lock guard: OK — forged'; then
  note_fail "a newline MANIFEST forged an OK verdict line"
else
  echo "ok: a newline MANIFEST cannot forge an OK verdict line"
fi

# An unresolvable newline-bearing BASH_SOURCE must not forge an annotation.
mkdir -p "$TMP/fakebin"
printf '#!/bin/sh\nexit 1\n' >"$TMP/fakebin/readlink"
chmod +x "$TMP/fakebin/readlink"
forge_script="$TMP/"$'check\n::error::FORGED-lock.sh'
cp "$CHECK" "$forge_script"
forge_out="$(PATH="$TMP/fakebin:/usr/bin:/bin" "$BASH" "$forge_script" 2>&1)" || forge_rc=$?
forge_rc=${forge_rc:-0}
if [ "$forge_rc" -ne 2 ] || printf '%s\n' "$forge_out" | grep -qx '::error::FORGED-lock.sh'; then
  note_fail "newline BASH_SOURCE must not forge an annotation"
else
  echo "ok: newline BASH_SOURCE diagnostic is escaped"
fi

# Symlink anchor (#24080): invoking a symlinked copy with no
# MANIFEST must resolve the default manifest in the script's own
# tree, not the decoy tree beside the symlink (no manifest there).
ANCHOR_REAL="$TMP/anchor-real"
mkdir -p "$ANCHOR_REAL/.github/scripts"
cp -r "$TMP/pkgs" "$ANCHOR_REAL/pkgs"
cp "$CHECK" "$ANCHOR_REAL/.github/scripts/check-fleet-lock.sh"
mkdir -p "$TMP/anchor-decoy/.github/scripts"
ln -s "$ANCHOR_REAL/.github/scripts/check-fleet-lock.sh" \
  "$TMP/anchor-decoy/.github/scripts/check-fleet-lock.sh"
if bash "$TMP/anchor-decoy/.github/scripts/check-fleet-lock.sh" >/dev/null 2>&1; then
  echo "ok: symlinked invocation checks the script tree, not the decoy tree"
else
  note_fail "symlinked invocation should check the script tree"
fi

if [ "$failures" -ne 0 ]; then
  echo "check-fleet-lock.test: $failures failure(s)"
  exit 1
fi
echo "check-fleet-lock.test: OK"
