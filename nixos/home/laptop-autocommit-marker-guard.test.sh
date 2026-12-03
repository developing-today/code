#!/usr/bin/env bash
# Regression test for darwin-nix#2353: the conflict-marker guard in
# laptop-autocommit.sh must refuse (exit 1, naming the paths) before
# committing when the staged diff ADDS merge-conflict-marker lines,
# so the every-minute sweep can never commit and push a poisoned
# file (the 2026-11-28 stash-pop pattern, code#16546). Oracle: the
# sandbox hatch-autocommit marker_guard (hatch-personal#86), mirrored
# here — added angle markers abort; a staged bare "=======" aborts
# only when the file's staged content already carries angle markers
# (separator pairing); a bare "=======" alone and exempt
# *.corrupt-* quarantine copies pass; a normal sweep is unaffected.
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

export GIT_AUTHOR_NAME=t GIT_AUTHOR_EMAIL=t@t \
  GIT_COMMITTER_NAME=t GIT_COMMITTER_EMAIL=t GIT_TERMINAL_PROMPT=0

ORIGIN="$TMP_ROOT/origin.git"
R="$TMP_ROOT/repo"

git init -q -b main --bare "$ORIGIN"
git clone -q "$ORIGIN" "$R"
git -C "$R" commit -q --allow-empty -m base --no-verify
printf 'alpha\nbeta\n' >"$R/notes.txt"
printf 'quarantine evidence\n' >"$R/state.corrupt-20261123.json"
git -C "$R" add notes.txt state.corrupt-20261123.json
git -C "$R" commit -q -m "add tracked files"
git -C "$R" push -q origin main

# Case 1: a normal small change is committed and pushed as today.
echo change >>"$R/notes.txt"
out="$(bash "$SCRIPT" "$R" 2>&1)"
code=$?
[ "$code" -eq 0 ] || fail "clean change: expected exit 0, got $code (out: $out)"
case "$out" in
*"committed tracked changes"*) ;;
*) fail "clean change: expected a commit, got: $out" ;;
esac
ahead="$(git -C "$R" rev-list --count "@{u}..HEAD")"
[ "$ahead" = "0" ] || fail "clean change: expected the commit to be pushed, ahead=$ahead"

# Case 2: added angle markers refuse the whole cycle, naming the file.
printf '<<<<<<< HEAD\nours\n=======\ntheirs\n>>>>>>> side\n' >>"$R/notes.txt"
before="$(git -C "$R" rev-parse HEAD)"
out="$(bash "$SCRIPT" "$R" 2>&1)"
code=$?
[ "$code" -eq 1 ] || fail "angle markers: expected exit 1, got $code (out: $out)"
case "$out" in
*"CONFLICT MARKERS staged"*"notes.txt"*) ;;
*) fail "angle markers: expected the named-path error, got: $out" ;;
esac
after="$(git -C "$R" rev-parse HEAD)"
[ "$before" = "$after" ] || fail "angle markers: a commit was made despite the guard"
git -C "$R" reset -q
git -C "$R" checkout -q -- notes.txt

# Case 3: separator pairing — the file's history already carries
# angle markers (hand-committed, bypassing the sweep); a sweep change
# adding only a bare "=======" still aborts.
printf '<<<<<<< HEAD\nours\n>>>>>>> side\n' >>"$R/notes.txt"
git -C "$R" add notes.txt
git -C "$R" commit -q -m "hand commit carrying markers"
git -C "$R" push -q origin main
printf '=======\n' >>"$R/notes.txt"
before="$(git -C "$R" rev-parse HEAD)"
out="$(bash "$SCRIPT" "$R" 2>&1)"
code=$?
[ "$code" -eq 1 ] || fail "separator pairing: expected exit 1, got $code (out: $out)"
case "$out" in
*"CONFLICT MARKERS staged"*"notes.txt"*) ;;
*) fail "separator pairing: expected the named-path error, got: $out" ;;
esac
after="$(git -C "$R" rev-parse HEAD)"
[ "$before" = "$after" ] || fail "separator pairing: a commit was made despite the guard"
git -C "$R" checkout -q HEAD~1 -- notes.txt 2>/dev/null || git -C "$R" checkout -q -- notes.txt
git -C "$R" reset -q

# Case 4: a bare "=======" in a file with no angle markers anywhere
# is legitimate content and sweeps clean.
printf '=======\n' >>"$R/notes.txt"
out="$(bash "$SCRIPT" "$R" 2>&1)"
code=$?
[ "$code" -eq 0 ] || fail "bare separator: expected exit 0, got $code (out: $out)"
case "$out" in
*"committed tracked changes"*) ;;
*) fail "bare separator: expected a commit, got: $out" ;;
esac

# Case 5: exempt quarantine copies (*.corrupt-*) may gain marker
# lines — they keep markers as evidence and must not wedge the sweep.
printf '<<<<<<< HEAD\nkept as evidence\n>>>>>>> side\n' >>"$R/state.corrupt-20261123.json"
out="$(bash "$SCRIPT" "$R" 2>&1)"
code=$?
[ "$code" -eq 0 ] || fail "corrupt exemption: expected exit 0, got $code (out: $out)"
case "$out" in
*"committed tracked changes"*) ;;
*) fail "corrupt exemption: expected a commit, got: $out" ;;
esac

if [ "$failures" -gt 0 ]; then
  echo "$failures failure(s)" >&2
  exit 1
fi
echo "laptop-autocommit marker-guard checks passed"
