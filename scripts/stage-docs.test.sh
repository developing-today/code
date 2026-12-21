#!/usr/bin/env bash
# Contract tests for stage-docs.sh (#23809): empty/nonexistent/magic
# PATH and help-junk are usage errors; normal dry-run still works.
set -euo pipefail

# Caller-set git redirection variables would retarget every fixture
# git call below at the caller's repository instead of the hermetic
# temp fixture (#24162, the #23879 pattern). Explicit redirected-env
# cases set GIT_DIR inline for the subprocess under test, so this
# top-level unset does not affect them.
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_OBJECT_DIRECTORY \
  GIT_ALTERNATE_OBJECT_DIRECTORIES GIT_COMMON_DIR
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CHECK="$SCRIPT_DIR/stage-docs.sh"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
failures=0
note_fail() {
  echo "FAIL: $1"
  failures=$((failures + 1))
}

repo="$TMP/repo"
mkdir -p "$repo/doc/hardware"
cd "$repo"
git init -q
git config user.email test@example.com
git config user.name test
echo hi >doc/hardware/a.md
echo x >ai-crawler-site-access-table.md
git add -A
git commit -qm init
echo new >doc/hardware/new.md

expect_rc() { # expect_rc <rc> <label> [args...]
  local want="$1" label="$2"
  shift 2
  local rc=0
  bash "$CHECK" "$@" >"$TMP/out" 2>&1 || rc=$?
  if [ "$rc" -eq "$want" ]; then echo "ok: $label (exit $rc)"; else
    note_fail "$label should exit $want (got $rc)"
    cat "$TMP/out"
  fi
}

expect_rc 0 "dry-run default scope" --dry-run
grep -q 'doc/hardware/new.md' "$TMP/out" || note_fail "dry-run should list the new doc"
expect_rc 0 "dry-run explicit path" --dry-run doc/hardware
expect_rc 0 "help alone" --help
expect_rc 1 "empty PATH" --dry-run ''
expect_rc 1 "nonexistent PATH" --dry-run nonexistent-xyz
expect_rc 1 "pathspec magic PATH" --dry-run ':(exclude)doc/hardware'
expect_rc 1 "glob PATH" --dry-run 'doc/*'
expect_rc 1 "help with junk" --help --bogus
expect_rc 1 "dry-run plus help" --dry-run --help
# Duplicate flags are usage errors (#24007), including mixed spellings.
expect_rc 1 "duplicate --dry-run" --dry-run --dry-run
expect_rc 1 "duplicate -n/--dry-run" -n --dry-run
expect_rc 1 "duplicate --all" --dry-run --all --all
expect_rc 1 "duplicate -a/--all" --dry-run -a --all
# Nothing was staged by any of the above.
if [ -n "$(git diff --cached --name-only)" ]; then
  note_fail "dry-run/usage paths must not stage anything"
fi

# Inherited git redirection must not retarget the script (#24007):
# with GIT_DIR/GIT_WORK_TREE pointing at another repo, a dry-run from
# this repo still enumerates this repo's files.
other="$TMP/other"
mkdir -p "$other/doc/hardware"
git -C "$other" init -q
echo other >"$other/doc/hardware/other.md"
rc=0
GIT_DIR="$other/.git" GIT_WORK_TREE="$other" bash "$CHECK" --dry-run >"$TMP/out" 2>&1 || rc=$?
if [ "$rc" -ne 0 ]; then
  note_fail "GIT_DIR-redirected dry-run should exit 0 (got $rc)"
  cat "$TMP/out"
elif ! grep -q 'doc/hardware/new.md' "$TMP/out"; then
  note_fail "GIT_DIR-redirected dry-run should list this repo's new doc"
  cat "$TMP/out"
elif grep -q 'other.md' "$TMP/out"; then
  note_fail "GIT_DIR-redirected dry-run must not list the other repo's files"
  cat "$TMP/out"
else
  echo "ok: GIT_DIR/GIT_WORK_TREE redirect ignored"
fi
# A leaked GIT_INDEX_FILE must not divert staging into an alternate
# index while reporting success: the real index gets the file.
rc=0
GIT_INDEX_FILE="$TMP/alt-index" bash "$CHECK" >"$TMP/out" 2>&1 || rc=$?
if [ "$rc" -ne 0 ]; then
  note_fail "GIT_INDEX_FILE run should exit 0 (got $rc)"
  cat "$TMP/out"
elif ! git diff --cached --name-only | grep -qx 'doc/hardware/new.md'; then
  note_fail "GIT_INDEX_FILE run should stage into the real index"
  cat "$TMP/out"
else
  echo "ok: GIT_INDEX_FILE redirect ignored"
fi

# Empty mktemp -d result must fail by name (#24109), never enumerate
# through "/untracked" at the filesystem root.
mkdir -p "$TMP/shims"
printf '#!/bin/sh\nexit 0\n' >"$TMP/shims/mktemp"
chmod +x "$TMP/shims/mktemp"
rc=0
PATH="$TMP/shims:$PATH" bash "$CHECK" --dry-run >"$TMP/out" 2>&1 || rc=$?
if [ "$rc" -ne 1 ]; then
  note_fail "empty mktemp dry-run should exit 1 (got $rc)"
  cat "$TMP/out"
elif ! grep -q 'mktemp -d failed' "$TMP/out"; then
  note_fail "empty mktemp dry-run should fail by name"
  cat "$TMP/out"
else
  echo "ok: empty mktemp fails by name"
fi

if [ "$failures" -ne 0 ]; then
  echo "stage-docs.test: $failures failure(s)"
  exit 1
fi
echo "stage-docs.test: OK"
