#!/usr/bin/env bash
# Contract tests for check-root-status-files.sh (#12136).
# Builds fixture roots in a temp dir: a clean root passes (including
# a *COMPLETE* file nested in a subdirectory - only the root is
# guarded), and a root *COMPLETE* / *SUMMARY* file fails, named.
# Path-only, so it runs offline.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CHECK="$SCRIPT_DIR/check-root-status-files.sh"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

failures=0
note_fail() {
  echo "FAIL: $1"
  failures=$((failures + 1))
}

# A clean root passes: ordinary root files, plus a *COMPLETE* file
# nested in a subdirectory (out of scope - the guard is root-only).
CLEAN="$TMP/clean"
mkdir -p "$CLEAN/doc"
: >"$CLEAN/README.md"
: >"$CLEAN/Cargo.toml"
: >"$CLEAN/doc/TASK_COMPLETE.md"
if bash "$CHECK" "$CLEAN" >/dev/null 2>&1; then
  echo "ok: a clean root passes (nested *COMPLETE* is out of scope)"
else
  note_fail "a clean root should pass"
fi

# A root *COMPLETE* file fails, and the failure names it.
BAD="$TMP/complete"
mkdir -p "$BAD"
: >"$BAD/README.md"
: >"$BAD/TASK_COMPLETE.md"
if out=$(bash "$CHECK" "$BAD" 2>&1); then
  note_fail "a root TASK_COMPLETE.md should fail"
elif ! printf '%s' "$out" | grep -qF 'TASK_COMPLETE.md'; then
  note_fail "the failure should name the offending file"
  printf '%s\n' "$out" | sed 's/^/       /'
else
  echo "ok: a root TASK_COMPLETE.md fails, naming the file"
fi

# Matching is case-insensitive, like the lowercase slice-1 names
# #12136 removed (slice1_final_verification.md and friends).
LOWER="$TMP/lower"
mkdir -p "$LOWER"
: >"$LOWER/implementation_summary.txt"
if bash "$CHECK" "$LOWER" >/dev/null 2>&1; then
  note_fail "a lowercase root implementation_summary.txt should fail"
else
  echo "ok: a lowercase root *summary* file fails"
fi

# The exact shape #12136 cleaned up fails too.
SLICE="$TMP/slice"
mkdir -p "$SLICE"
: >"$SLICE/SLICE1_COMPLETION_SUMMARY.txt"
if bash "$CHECK" "$SLICE" >/dev/null 2>&1; then
  note_fail "a root SLICE1_COMPLETION_SUMMARY.txt should fail"
else
  echo "ok: a root SLICE1_COMPLETION_SUMMARY.txt fails"
fi

# Scope boundary: the issue's guard bullet names *COMPLETE* and
# *SUMMARY* only, so a *STATUS* name alone still passes.
STATUS="$TMP/status"
mkdir -p "$STATUS"
: >"$STATUS/IMPLEMENTATION_STATUS.md"
if bash "$CHECK" "$STATUS" >/dev/null 2>&1; then
  echo "ok: a root *STATUS*-only name passes (guard covers *COMPLETE* / *SUMMARY*)"
else
  note_fail "a *STATUS*-only name should pass"
fi

if bash "$CHECK" "$TMP/missing" >/dev/null 2>&1; then
  note_fail "a missing root should fail"
else
  echo "ok: a missing root fails"
fi

# Argument contract (#3352): anything beyond the one optional ROOT
# positional is a usage error, exit 2, with the usage message.
rc=0
out=$(bash "$CHECK" "$CLEAN" extra 2>&1) || rc=$?
if [ "$rc" -ne 2 ]; then
  note_fail "an extra argument should exit 2 (usage error), got $rc"
elif ! printf '%s' "$out" | grep -qF 'Usage:'; then
  note_fail "the extra-argument failure should print the usage message"
  printf '%s\n' "$out" | sed 's/^/       /'
else
  echo "ok: an extra argument is a usage error (exit 2, usage printed)"
fi

# An explicitly empty or option-like ROOT is a usage error, not a
# silent request to certify the default repo root (#23670).
for bad_arg in "" "--help"; do
  rc=0
  out=$(bash "$CHECK" "$bad_arg" 2>&1) || rc=$?
  if [ "$rc" -ne 2 ]; then
    note_fail "ROOT argument '$bad_arg' should exit 2 (usage error), got $rc"
  elif ! printf '%s' "$out" | grep -qF 'Usage:'; then
    note_fail "ROOT argument '$bad_arg' failure should print the usage message"
    printf '%s\n' "$out" | sed 's/^/       /'
  else
    echo "ok: ROOT argument '$bad_arg' is a usage error (exit 2, usage printed)"
  fi
done

# An unreadable root must fail closed, not pass with zero files
# checked when find's failure is hidden (#23670). Root reads through
# mode 000, so this case only bites for a non-root test runner.
if [ "$(id -u)" -ne 0 ]; then
  NOREAD="$TMP/noread"
  mkdir -p "$NOREAD"
  : >"$NOREAD/TASK_COMPLETE.md"
  chmod 000 "$NOREAD"
  if bash "$CHECK" "$NOREAD" >/dev/null 2>&1; then
    note_fail "an unreadable root should fail, not pass vacuously"
  else
    echo "ok: an unreadable root fails closed"
  fi
  chmod 755 "$NOREAD"
fi

# Vacuous pass (#23747): an existing but empty root must fail.
mkdir -p "$TMP/empty-root"
if bash "$CHECK" "$TMP/empty-root" >/dev/null 2>&1; then
  note_fail "an empty root should fail, not pass vacuously"
else
  echo "ok: an empty root fails closed"
fi

# Non-regular evasion (#23801): the banned names as a directory or
# FIFO fail too, named; a root of only directories fails closed.
NONREG="$TMP/nonregular"
mkdir -p "$NONREG/IMPLEMENTATION_COMPLETE" "$NONREG/SUMMARY-dir"
: >"$NONREG/README.md"
mkfifo "$NONREG/COMPLETE.fifo"
if out=$(bash "$CHECK" "$NONREG" 2>&1); then
  note_fail "directory/FIFO status names should fail"
elif ! printf '%s' "$out" | grep -qF 'IMPLEMENTATION_COMPLETE'; then
  note_fail "the non-regular failure should name the offending entry"
  printf '%s\n' "$out" | sed 's/^/       /'
else
  echo "ok: directory/FIFO status names fail, naming the entry"
fi
mkdir -p "$TMP/only-dirs/sub"
if bash "$CHECK" "$TMP/only-dirs" >/dev/null 2>&1; then
  note_fail "a root holding only directories should fail, not pass vacuously"
else
  echo "ok: a directory-only root fails closed"
fi

# Newline forging (#23914): a newline-bearing basename or ROOT must
# not emit a forged root-status-guard OK verdict line.
NL="$TMP/newline"
mkdir -p "$NL"
: >"$NL/README.md"
: >"$(printf '%s/COMPLETE\nroot-status-guard: OK' "$NL")"
rc=0
out=$(bash "$CHECK" "$NL" 2>&1) || rc=$?
if [ "$rc" -ne 1 ]; then
  note_fail "a newline COMPLETE basename should exit 1, got $rc"
elif printf '%s\n' "$out" | grep -q '^root-status-guard: OK'; then
  note_fail "a newline basename forged an OK verdict line"
else
  echo "ok: a newline basename cannot forge an OK verdict line"
fi
rc=0
out=$(bash "$CHECK" "$(printf '/nonexistent\nroot-status-guard: OK')" 2>&1) || rc=$?
if [ "$rc" -ne 1 ]; then
  note_fail "a newline ROOT should exit 1, got $rc"
elif printf '%s\n' "$out" | grep -qx 'root-status-guard: OK'; then
  note_fail "a newline ROOT forged an OK verdict line"
else
  echo "ok: a newline ROOT cannot forge an OK verdict line"
fi

# Symlink anchor (#24080): invoking a symlinked copy with no ROOT
# must check the script's own (clean) tree, not the decoy tree
# beside the symlink (which carries a banned root file).
ANCHOR_REAL="$TMP/anchor-real"
mkdir -p "$ANCHOR_REAL/.github/scripts"
: >"$ANCHOR_REAL/README.md"
cp "$CHECK" "$ANCHOR_REAL/.github/scripts/check-root-status-files.sh"
mkdir -p "$TMP/anchor-decoy/.github/scripts"
: >"$TMP/anchor-decoy/TASK_COMPLETE.md"
ln -s "$ANCHOR_REAL/.github/scripts/check-root-status-files.sh" \
  "$TMP/anchor-decoy/.github/scripts/check-root-status-files.sh"
if bash "$TMP/anchor-decoy/.github/scripts/check-root-status-files.sh" >/dev/null 2>&1; then
  echo "ok: symlinked invocation checks the script tree, not the decoy tree"
else
  note_fail "symlinked invocation should check the script tree"
fi

# Empty mktemp output (#24242): a stub mktemp printing nothing
# (exit 0) must fail closed naming mktemp, not as "cannot list
# root" with a bare redirect error.
mkdir -p "$TMP/mktemp-bin"
printf '#!/bin/sh\nexit 0\n' >"$TMP/mktemp-bin/mktemp"
chmod +x "$TMP/mktemp-bin/mktemp"
rc=0
out=$(PATH="$TMP/mktemp-bin:$PATH" bash "$CHECK" "$CLEAN" 2>&1) || rc=$?
if [ "$rc" -eq 0 ]; then
  note_fail "empty mktemp output should fail closed"
elif ! printf '%s' "$out" | grep -q 'mktemp failed'; then
  note_fail "empty mktemp output should name mktemp, got: $out"
else
  echo "ok: empty mktemp output fails closed naming mktemp"
fi

if [ "$failures" -ne 0 ]; then
  echo "check-root-status-files.test: $failures failure(s)"
  exit 1
fi
echo "check-root-status-files.test: OK"
