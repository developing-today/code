#!/usr/bin/env bash
# pm-git-sync-quarantine.test.sh — pins pm-git-sync's clone hygiene
# (2026-11-20): untracked files are moved aside (content kept) and the
# pull goes ahead; tracked edits and a non-main branch still refuse.
# Registered worktrees are never moved (#32978); quarantine retention
# and the large-move alert are pinned too.
# Self-contained: builds a throwaway origin + clone under a temp dir.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
sync="$here/pm-git-sync.sh"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

export GIT_AUTHOR_NAME=test GIT_AUTHOR_EMAIL=test@example.invalid
export GIT_COMMITTER_NAME=test GIT_COMMITTER_EMAIL=test@example.invalid
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1

fail() {
  echo "FAIL: $*" >&2
  exit 1
}

git init -q --bare -b main "$tmp/origin.git"
git clone -q "$tmp/origin.git" "$tmp/seed" 2>/dev/null
(cd "$tmp/seed" && printf 'ignored.log\n' >.gitignore && echo one >tracked.txt &&
  git add . && git commit -qm one && git push -q origin main)
git clone -q "$tmp/origin.git" "$tmp/clone"
(cd "$tmp/seed" && echo two >tracked.txt && git commit -qam two && git push -q origin main)

export PM_GIT_SYNC_REPO="$tmp/clone"
export PM_GIT_SYNC_QUARANTINE="$tmp/quarantine"

# 0. A distinct registered worktree on main is reported in this cycle.
git -C "$tmp/clone" worktree add --force -q "$tmp/main-holder" main
out="$(bash "$sync" 2>&1)" || fail "main-holder alert case exited non-zero: $out"
printf '%s\n' "$out" | grep -Fq "ALERT (#8170) registered worktree holds main: $tmp/main-holder" ||
  fail "no main-holder alert in sync output: $out"
# Sync advances main, so the deliberately shared branch leaves this test-only
# worktree dirty. Force-remove only this disposable fixture before the suite
# checks branch switching; the trap removes the rest of the temporary clone.
git -C "$tmp/clone" worktree remove --force "$tmp/main-holder"

# 1. Untracked files (top level and nested, with a space) are moved aside;
#    ignored files stay; the pull lands.
echo ledger >"$tmp/clone/advocate-ledger.md"
mkdir -p "$tmp/clone/pm-stack/x"
echo nested >"$tmp/clone/pm-stack/x/fire log.txt"
echo keep >"$tmp/clone/ignored.log"
out="$(bash "$sync" 2>&1)" || fail "untracked case exited non-zero: $out"
printf '%s\n' "$out" | grep -q "moved 2 untracked file(s)" || fail "no move summary: $out"
[ ! -e "$tmp/clone/advocate-ledger.md" ] || fail "untracked file left in clone"
[ -e "$tmp/clone/ignored.log" ] || fail "ignored file was moved"
q="$(find "$tmp/quarantine" -name advocate-ledger.md)"
[ "$(cat "$q")" = ledger ] || fail "quarantined content changed"
[ "$(cat "$(dirname "$q")/pm-stack/x/fire log.txt")" = nested ] || fail "nested path not kept"
[ "$(cat "$tmp/clone/tracked.txt")" = two ] || fail "pull did not land"
[ -z "$(git -C "$tmp/clone" status --porcelain)" ] || fail "clone not clean"

# 2. A tracked edit still refuses, and nothing untracked is moved.
(cd "$tmp/seed" && echo three >tracked.txt && git commit -qam three && git push -q origin main)
echo local >"$tmp/clone/tracked.txt"
echo stray >"$tmp/clone/stray.md"
if out="$(bash "$sync" 2>&1)"; then fail "tracked edit did not refuse: $out"; fi
printf '%s\n' "$out" | grep -q "working tree is dirty" || fail "wrong refusal: $out"
[ -e "$tmp/clone/stray.md" ] || fail "moved untracked file despite refusing"
git -C "$tmp/clone" checkout -q -- tracked.txt

# 3. Off main still refuses.
git -C "$tmp/clone" checkout -q -b side
if out="$(bash "$sync" 2>&1)"; then fail "off-main did not refuse: $out"; fi
printf '%s\n' "$out" | grep -q "not main" || fail "wrong off-main refusal: $out"
git -C "$tmp/clone" checkout -q main

# 4. Back on main with only the untracked file: it moves and the pull lands.
out="$(bash "$sync" 2>&1)" || fail "recovery run exited non-zero: $out"
[ "$(cat "$tmp/clone/tracked.txt")" = three ] || fail "recovery pull did not land"
[ ! -e "$tmp/clone/stray.md" ] || fail "stray left in clone"

# 5. An untracked .gitignore refuses and moves nothing, so the files it
#    ignores never surface as untracked.
mkdir -p "$tmp/clone/local/cache"
printf 'cache/\n' >"$tmp/clone/local/.gitignore"
echo data >"$tmp/clone/local/cache/data.bin"
echo note >"$tmp/clone/local/note.md"
if out="$(bash "$sync" 2>&1)"; then fail "untracked .gitignore did not refuse: $out"; fi
printf '%s\n' "$out" | grep -q "untracked .gitignore" || fail "wrong .gitignore refusal: $out"
[ -e "$tmp/clone/local/.gitignore" ] && [ -e "$tmp/clone/local/note.md" ] &&
  [ -e "$tmp/clone/local/cache/data.bin" ] || fail "moved files despite refusing"

# 6. Registered worktrees inside the clone are never moved (#32978):
#    untracked files inside a worktree under .worktrees/ and inside a
#    worktree elsewhere in the clone stay put, while a genuine stray
#    at the top level still moves and the pull lands.
rm -rf "$tmp/clone/local"
(cd "$tmp/seed" && echo four >tracked.txt && git commit -qam four && git push -q origin main)
mkdir -p "$tmp/clone/.worktrees"
git -C "$tmp/clone" worktree add -q -b lane-wt "$tmp/clone/.worktrees/lane1"
git -C "$tmp/clone" worktree add -q -b lane-wt2 "$tmp/clone/wt-lane2"
mkdir -p "$tmp/clone/.worktrees/lane1/notes"
echo lane >"$tmp/clone/.worktrees/lane1/lane-notes.md"
echo deep >"$tmp/clone/.worktrees/lane1/notes/deep.txt"
echo lane2 >"$tmp/clone/wt-lane2/lane2-notes.md"
echo stray2 >"$tmp/clone/stray2.md"
out="$(bash "$sync" 2>&1)" || fail "worktree case exited non-zero: $out"
printf '%s\n' "$out" | grep -q "moved 1 untracked file(s)" || fail "worktree case moved the wrong count: $out"
printf '%s\n' "$out" | grep -q "inside registered worktrees in place" || fail "no worktree skip summary: $out"
[ "$(cat "$tmp/clone/.worktrees/lane1/lane-notes.md")" = lane ] || fail "worktree file under .worktrees/ was moved"
[ "$(cat "$tmp/clone/.worktrees/lane1/notes/deep.txt")" = deep ] || fail "nested worktree file was moved"
[ "$(cat "$tmp/clone/wt-lane2/lane2-notes.md")" = lane2 ] || fail "file in registered worktree outside .worktrees/ was moved"
[ ! -e "$tmp/clone/stray2.md" ] || fail "stray file was not moved in worktree case"
[ -n "$(find "$tmp/quarantine" -name stray2.md)" ] || fail "stray file not in quarantine"
[ "$(cat "$tmp/clone/tracked.txt")" = four ] || fail "worktree-case pull did not land"
[ -z "$(git -C "$tmp/clone" status --porcelain --untracked-files=no)" ] || fail "clone tracked state dirty after worktree case"

# 7. Retention (#32978): a successful run deletes stamp entries older
#    than the retention age and keeps fresh ones. (Every earlier case
#    already ran the prune with the default age; the entries those
#    runs created survived, as case 1 asserted after its run.)
old_entry="$tmp/quarantine/20200101T000000Z-111"
fresh_entry="$tmp/quarantine/29990101T000000Z-222"
mkdir -p "$old_entry" "$fresh_entry"
echo old >"$old_entry/old.txt"
echo fresh >"$fresh_entry/fresh.txt"
touch -d '40 days ago' "$old_entry"
out="$(bash "$sync" 2>&1)" || fail "retention run exited non-zero: $out"
printf '%s\n' "$out" | grep -q "pruned quarantine entry 20200101T000000Z-111" || fail "no prune log line: $out"
[ ! -e "$old_entry" ] || fail "old quarantine entry was not pruned"
[ -e "$fresh_entry/fresh.txt" ] || fail "fresh quarantine entry was pruned"

# 8. A non-stamp directory in the quarantine root is never pruned,
#    however old; and with a tiny alert threshold a small move logs
#    the large-move ALERT naming the moved path (#32978).
mkdir -p "$tmp/quarantine/keepme"
echo keep >"$tmp/quarantine/keepme/keep.txt"
touch -d '40 days ago' "$tmp/quarantine/keepme"
echo bigstray >"$tmp/clone/bigstray.md"
out="$(PM_GIT_SYNC_QUARANTINE_ALERT_BYTES=4 bash "$sync" 2>&1)" || fail "alert run exited non-zero: $out"
printf '%s\n' "$out" | grep -q "ALERT (#32978) one quarantine move took 1 file(s)" || fail "no large-move alert: $out"
printf '%s\n' "$out" | grep -q "bigstray.md" || fail "alert did not name the moved path: $out"
[ -e "$tmp/quarantine/keepme/keep.txt" ] || fail "non-stamp quarantine directory was pruned"
[ ! -e "$tmp/clone/bigstray.md" ] || fail "alert-case stray was not moved"

echo "pm-git-sync quarantine suite passed."
