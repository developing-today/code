#!/usr/bin/env bash
# Regression test for code#17173: the mass-deletion guard in
# laptop-autocommit.sh must refuse (exit 1, naming the counts)
# before committing when the staged diff's deletions look like
# absence, not intent — parity with the sandbox hatch-autocommit
# deletion_guard (hatch-personal#144). Oracle: the guard's own
# contract — abort when deleted files exceed
# HATCH_AUTOCOMMIT_MAX_DELETED_FILES (default 100), or deleted
# lines exceed HATCH_AUTOCOMMIT_MAX_DELETED_LINES (default 10000)
# at more than HATCH_AUTOCOMMIT_MAX_DELETED_RATIO (default 20)
# times the added lines; anything else passes. The 2026-11-28
# incident shape (5,300 files / ~2.19M lines deleted by a partial
# checkout's snapshot) trips both triggers; a large but balanced
# rewrite must NOT trip.
#
# Method: full-script harness in the shape of
# laptop-autocommit-marker-guard.test.sh — each case runs the
# shipped script against a throwaway repo with a local bare
# origin. Against a script without the guard, cases 2, 4 and 6
# commit the mass deletion and fail — those are the negative
# controls.
set -uo pipefail

SELF_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
SCRIPT="$SELF_DIR/laptop-autocommit.sh"

TMP_ROOT="$(mktemp -d)"
trap 'rm -rf "$TMP_ROOT"' EXIT
failures=0
fail() {
  echo "FAIL: $1" >&2
  failures=$((failures + 1))
}
pass() { echo "ok   - $1"; }

export GIT_AUTHOR_NAME=t GIT_AUTHOR_EMAIL=t@t \
  GIT_COMMITTER_NAME=t GIT_COMMITTER_EMAIL=t GIT_TERMINAL_PROMPT=0

# setup_repo <name> <file-count> <lines-each> — a repo on main with
# a bare origin, N seeded tracked files committed and pushed.
setup_repo() {
  _origin="$TMP_ROOT/$1.origin.git"
  _r="$TMP_ROOT/$1"
  git init -q -b main --bare "$_origin"
  git clone -q "$_origin" "$_r"
  git -C "$_r" commit -q --allow-empty -m base --no-verify
  _i=1
  while [ "$_i" -le "$2" ]; do
    seq 1 "$3" >"$_r/file-$_i.txt"
    _i=$((_i + 1))
  done
  git -C "$_r" add -A
  git -C "$_r" commit -q -m seed
  git -C "$_r" push -q origin main
  echo "$_r"
}

# Case 1: ordinary tick — a few edits + two deletions pass and are
# committed and pushed as today.
R="$(setup_repo small 5 10)"
echo extra >>"$R/file-1.txt"
rm "$R/file-4.txt" "$R/file-5.txt"
out="$(bash "$SCRIPT" "$R" 2>&1)"
code=$?
[ "$code" -eq 0 ] || fail "small diff: expected exit 0, got $code (out: $out)"
case "$out" in
*"committed tracked changes"*) pass "small mixed diff with 2 deletions passes" ;;
*) fail "small diff: expected a commit, got: $out" ;;
esac

# Case 2: file-count trigger — 101 deleted files aborts, nothing
# is committed, and the error names the deleted-file count.
R="$(setup_repo massfiles 101 3)"
find "$R" -name 'file-*.txt' -delete
before="$(git -C "$R" rev-parse HEAD)"
out="$(bash "$SCRIPT" "$R" 2>&1)"
code=$?
[ "$code" -eq 1 ] || fail "101 deletions: expected exit 1, got $code (out: $out)"
case "$out" in
*"MASS DELETION staged"*"101 files deleted"*) pass "101 deleted files aborts (file-count trigger, count named)" ;;
*) fail "101 deletions: expected the named-count error, got: $out" ;;
esac
after="$(git -C "$R" rev-parse HEAD)"
[ "$before" = "$after" ] || fail "101 deletions: a commit was made despite the guard"

# Case 3: boundary — exactly 100 deleted files (the default
# limit) passes.
R="$(setup_repo edge100 100 3)"
find "$R" -name 'file-*.txt' -delete
out="$(bash "$SCRIPT" "$R" 2>&1)"
code=$?
[ "$code" -eq 0 ] || fail "100 deletions: expected exit 0, got $code (out: $out)"
case "$out" in
*"committed tracked changes"*) pass "exactly 100 deleted files passes (at the limit)" ;;
*) fail "100 deletions: expected a commit, got: $out" ;;
esac

# Case 4: line-ratio trigger — few files, 12000 lines deleted,
# almost nothing added, aborts.
R="$(setup_repo masslines 2 6000)"
rm "$R/file-1.txt" "$R/file-2.txt"
before="$(git -C "$R" rev-parse HEAD)"
out="$(bash "$SCRIPT" "$R" 2>&1)"
code=$?
[ "$code" -eq 1 ] || fail "12000-line deletion: expected exit 1, got $code (out: $out)"
case "$out" in
*"MASS DELETION staged"*"12000 lines deleted"*) pass "12000 lines deleted vs ~0 added aborts (line-ratio trigger)" ;;
*) fail "12000-line deletion: expected the named-count error, got: $out" ;;
esac
after="$(git -C "$R" rev-parse HEAD)"
[ "$before" = "$after" ] || fail "12000-line deletion: a commit was made despite the guard"

# Case 5: large balanced rewrite — 12000 deleted, 12000 added —
# passes.
R="$(setup_repo rewrite 2 6000)"
seq 10001 16000 >"$R/file-1.txt"
seq 20001 26000 >"$R/file-2.txt"
out="$(bash "$SCRIPT" "$R" 2>&1)"
code=$?
[ "$code" -eq 0 ] || fail "balanced rewrite: expected exit 0, got $code (out: $out)"
case "$out" in
*"committed tracked changes"*) pass "balanced 12000/12000 rewrite passes" ;;
*) fail "balanced rewrite: expected a commit, got: $out" ;;
esac

# Case 6: file-limit override — HATCH_AUTOCOMMIT_MAX_DELETED_FILES=3
# makes 5 deletions abort.
R="$(setup_repo override 6 3)"
find "$R" -name 'file-*.txt' -delete
out="$(HATCH_AUTOCOMMIT_MAX_DELETED_FILES=3 bash "$SCRIPT" "$R" 2>&1)"
code=$?
[ "$code" -eq 1 ] || fail "override files=3: expected exit 1, got $code (out: $out)"
case "$out" in
*"MASS DELETION staged"*) pass "HATCH_AUTOCOMMIT_MAX_DELETED_FILES=3 makes 5 deletions abort" ;;
*) fail "override files=3: expected the guard error, got: $out" ;;
esac

# Case 7: line-limit override — HATCH_AUTOCOMMIT_MAX_DELETED_LINES=100
# makes a 200-line deletion (vs 3 edited-in lines) abort.
R="$(setup_repo lineoverride 1 200)"
rm "$R/file-1.txt"
out="$(HATCH_AUTOCOMMIT_MAX_DELETED_LINES=100 bash "$SCRIPT" "$R" 2>&1)"
code=$?
[ "$code" -eq 1 ] || fail "override lines=100: expected exit 1, got $code (out: $out)"
case "$out" in
*"MASS DELETION staged"*) pass "HATCH_AUTOCOMMIT_MAX_DELETED_LINES=100 makes a 200-line deletion abort" ;;
*) fail "override lines=100: expected the guard error, got: $out" ;;
esac

# Case 8: raised file limit — HATCH_AUTOCOMMIT_MAX_DELETED_FILES=200
# lets 150 deletions pass.
R="$(setup_repo raised 150 3)"
find "$R" -name 'file-*.txt' -delete
out="$(HATCH_AUTOCOMMIT_MAX_DELETED_FILES=200 bash "$SCRIPT" "$R" 2>&1)"
code=$?
[ "$code" -eq 0 ] || fail "raised limit 200: expected exit 0, got $code (out: $out)"
case "$out" in
*"committed tracked changes"*) pass "HATCH_AUTOCOMMIT_MAX_DELETED_FILES=200 lets 150 deletions pass" ;;
*) fail "raised limit 200: expected a commit, got: $out" ;;
esac

if [ "$failures" -eq 0 ]; then
  echo "deletion-guard: all cases passed"
else
  echo "deletion-guard: $failures case(s) failed" >&2
  exit 1
fi
