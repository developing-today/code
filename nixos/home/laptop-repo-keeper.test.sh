#!/usr/bin/env bash
# Exercises the real keeper against temporary primary repos: tracked
# residue, untracked files beside the edits and the deploy-clone
# opt-out must block snapshot commits, while clean trees still snapshot.
# An untracked secret inside a wholly untracked directory (code#2268)
# must never be swept into a snapshot (status collapses it to `?? dir/`).
set -uo pipefail

SELF_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
SCRIPT="$SELF_DIR/laptop-repo-keeper.sh"
[ -f "$SCRIPT" ] || {
  echo "FAIL: script not found at $SCRIPT" >&2
  exit 1
}

TMP_ROOT="$(mktemp -d)"
trap 'rm -rf "$TMP_ROOT"' EXIT
failures=0
fail() {
  echo "FAIL: $1" >&2
  failures=$((failures + 1))
}
check() {
  if [ "$2" != "$3" ]; then fail "$1 — expected [$2], got [$3]"; fi
}

export GIT_AUTHOR_NAME="repo-keeper test"
export GIT_AUTHOR_EMAIL="test@example.invalid"
export GIT_COMMITTER_NAME="repo-keeper test"
export GIT_COMMITTER_EMAIL="test@example.invalid"
export GIT_CONFIG_COUNT=1
export GIT_CONFIG_KEY_0="commit.gpgsign"
export GIT_CONFIG_VALUE_0="false"

new_repo() { # $1 repository directory
  mkdir -p "$1"
  git init -q -b main "$1"
  printf 'before\n' >"$1/tracked.txt"
  git -C "$1" add -- tracked.txt
  git -C "$1" commit -q -m initial
}
run_keeper() { # $1 fixture HOME, $2 output log
  HOME="$1" bash "$SCRIPT" >"$2" 2>&1
}

# A tracked residue filename blocks the keeper's all-tracked snapshot,
# including the other ordinary tracked changes in the same tree.
H1="$TMP_ROOT/residue-home"
R1="$H1/code"
new_repo "$R1"
residue_paths=(
  'residue/file.bak'
  'residue/file.bak-2026-11-02'
  'residue/file.backup'
  'residue/.pre-warm-state'
  'residue/resume-build'
  'residue/proxy.mjs.new'
  # Mid-name forms (code#16014): the warm-up scripts produce names like
  # codex-proxy.mjs.pre-warm-<date>, where the residue marker sits after
  # a real basename, not at its start.
  'bin/codex-proxy.mjs.pre-warm-20261024'
  'bin/foo.resume-build'
)
for path in "${residue_paths[@]}"; do
  mkdir -p "$R1/$(dirname "$path")"
  printf 'preserved fixture\n' >"$R1/$path"
done
git -C "$R1" add -- "${residue_paths[@]}"
git -C "$R1" commit -q -m 'add residue fixtures'
printf 'snapshot candidate\n' >>"$R1/tracked.txt"
run_keeper "$H1" "$TMP_ROOT/residue.log"

check 'residue case: no snapshot commit' '2' "$(git -C "$R1" rev-list --count HEAD)"
check 'residue case: ordinary tracked edit remains dirty' \
  'tracked.txt' "$(git -C "$R1" diff --name-only)"
grep -Fq -- 'TRACKED RESIDUE NOT committed' "$TMP_ROOT/residue.log" ||
  fail 'residue case: report missing tracked-residue refusal'
for path in "${residue_paths[@]}"; do
  grep -Fq -- "$path" "$TMP_ROOT/residue.log" ||
    fail "residue case: report missing $path"
done

# Without residue, the normal tracked-change snapshot still commits.
H2="$TMP_ROOT/clean-home"
R2="$H2/code"
new_repo "$R2"
printf 'snapshot candidate\n' >>"$R2/tracked.txt"
run_keeper "$H2" "$TMP_ROOT/clean.log"
check 'clean case: tracked snapshot committed' '2' "$(git -C "$R2" rev-list --count HEAD)"
grep -Fq -- 'committed 1 tracked entries on main' "$TMP_ROOT/clean.log" ||
  fail 'clean case: report missing successful snapshot'

# A dirty primary that is BEHIND origin must not be snapshot-committed:
# the commit would land on a stale base, putting the primary ahead AND
# behind (diverged) at once, after which neither the keeper nor
# pm-git-sync can move it (code#4464).
ORIGIN_BARE="$TMP_ROOT/origin.git"
git init -q --bare -b main "$ORIGIN_BARE"
ADV="$TMP_ROOT/advancer"
git clone -q "$ORIGIN_BARE" "$ADV"
printf 'before\n' >"$ADV/tracked.txt"
git -C "$ADV" add -- tracked.txt
git -C "$ADV" commit -q -m initial
git -C "$ADV" push -q origin main

H3="$TMP_ROOT/behind-home"
R3="$H3/code"
git clone -q "$ORIGIN_BARE" "$R3"
printf 'upstream\n' >>"$ADV/tracked.txt"
git -C "$ADV" commit -q -am upstream
git -C "$ADV" push -q origin main
printf 'local edit\n' >>"$R3/tracked.txt"
run_keeper "$H3" "$TMP_ROOT/behind.log"
check 'behind case: no snapshot commit on stale base' '1' "$(git -C "$R3" rev-list --count HEAD)"
check 'behind case: tracked edit remains dirty' \
  'tracked.txt' "$(git -C "$R3" diff --name-only)"
grep -Fq -- 'NOT committed' "$TMP_ROOT/behind.log" ||
  fail 'behind case: report missing stale-base refusal'
grep -Fq -- 'behind origin/main' "$TMP_ROOT/behind.log" ||
  fail 'behind case: report missing behind count'

# The same dirty tree on an up-to-date base still snapshots and pushes.
H4="$TMP_ROOT/current-home"
R4="$H4/code"
git clone -q "$ORIGIN_BARE" "$R4"
printf 'local edit\n' >>"$R4/tracked.txt"
run_keeper "$H4" "$TMP_ROOT/current.log"
check 'current case: snapshot committed on up-to-date base' '3' "$(git -C "$R4" rev-list --count HEAD)"
check 'current case: snapshot pushed to origin' \
  "$(git -C "$R4" rev-parse HEAD)" "$(git --git-dir="$ORIGIN_BARE" rev-parse main)"

# A local-only repo has no upstream default to align to. In detached
# HEAD, skip it rather than falling back to main (which can move a clean
# checkout or produce an empty-branch warning for a dirty one).
H5="$TMP_ROOT/detached-clean-home"
R5="$H5/code"
new_repo "$R5"
git -C "$R5" checkout -q --detach HEAD
run_keeper "$H5" "$TMP_ROOT/detached-clean.log"
check 'detached clean case: remains detached' '' \
  "$(git -C "$R5" symbolic-ref --short -q HEAD || true)"
grep -Fq -- 'detached HEAD without origin — skipped' "$TMP_ROOT/detached-clean.log" ||
  fail 'detached clean case: report missing skip reason'
! grep -Fq -- 'primary was on  (clean)' "$TMP_ROOT/detached-clean.log" ||
  fail 'detached clean case: keeper attempted to move detached checkout'

H6="$TMP_ROOT/detached-dirty-home"
R6="$H6/code"
new_repo "$R6"
git -C "$R6" checkout -q --detach HEAD
printf 'preserve this edit\n' >>"$R6/tracked.txt"
run_keeper "$H6" "$TMP_ROOT/detached-dirty.log"
check 'detached dirty case: remains detached' '' \
  "$(git -C "$R6" symbolic-ref --short -q HEAD || true)"
check 'detached dirty case: tracked edit preserved' '1' \
  "$(git -C "$R6" diff --numstat | wc -l | tr -d ' ')"
grep -Fq -- 'detached HEAD without origin — skipped' "$TMP_ROOT/detached-dirty.log" ||
  fail 'detached dirty case: report missing skip reason'
! grep -Fq -- 'PRIMARY ON  ' "$TMP_ROOT/detached-dirty.log" ||
  fail 'detached dirty case: report contains an empty branch name'

# A secret inside a wholly untracked directory (code#2268) blocks the
# snapshot: default porcelain collapses it to `?? config/`, while the
# guard must inspect individual untracked paths.
H7="$TMP_ROOT/untracked-secret-home"
R7="$H7/code"
new_repo "$R7"
printf 'snapshot candidate\n' >>"$R7/tracked.txt"
mkdir -p "$R7/config"
printf 'synthetic fixture only; not a credential\n' >"$R7/config/credentials.json"
run_keeper "$H7" "$TMP_ROOT/untracked-secret.log"

check 'untracked-secret case: tracked snapshot is blocked' \
  '1' "$(git -C "$R7" rev-list --count HEAD)"
check 'untracked-secret case: tracked edit remains dirty' \
  'tracked.txt' "$(git -C "$R7" diff --name-only)"
check 'untracked-secret case: secret still untracked on disk' \
  '?? config/' "$(git -C "$R7" status --porcelain -- config)"
grep -Fq -- 'untracked file(s)' "$TMP_ROOT/untracked-secret.log" ||
  fail 'untracked-secret case: report missing untracked count'
grep -Fq -- 'secret-shaped path present' "$TMP_ROOT/untracked-secret.log" ||
  fail 'untracked-secret case: report missing secret-shaped-path refusal'

# Untracked files beside tracked edits are usually one change: a
# tracked-only snapshot would push half of it (code#12162, where
# server.ts imported a prompts.ts that stayed untracked). The keeper
# holds the snapshot and leaves both halves on disk.
H8="$TMP_ROOT/untracked-ordinary-home"
R8="$H8/code"
new_repo "$R8"
printf 'snapshot candidate\n' >>"$R8/tracked.txt"
mkdir -p "$R8/notes"
printf 'ordinary fixture\n' >"$R8/notes/readme.txt"
run_keeper "$H8" "$TMP_ROOT/untracked-ordinary.log"
check 'untracked-ordinary case: no tracked-only snapshot' \
  '1' "$(git -C "$R8" rev-list --count HEAD)"
check 'untracked-ordinary case: tracked edit remains dirty' \
  'tracked.txt' "$(git -C "$R8" diff --name-only)"
check 'untracked-ordinary case: ordinary file remains untracked' \
  '?? notes/' "$(git -C "$R8" status --porcelain -- notes)"
grep -Fq -- 'would push half a change' "$TMP_ROOT/untracked-ordinary.log" ||
  fail 'untracked-ordinary case: report missing half-change hold'

# Ignored files are not untracked work: the snapshot still commits.
H9="$TMP_ROOT/ignored-home"
R9="$H9/code"
new_repo "$R9"
printf 'build/\n' >"$R9/.gitignore"
git -C "$R9" add -- .gitignore
git -C "$R9" commit -q -m ignore
mkdir -p "$R9/build"
printf 'artifact\n' >"$R9/build/out.txt"
printf 'snapshot candidate\n' >>"$R9/tracked.txt"
run_keeper "$H9" "$TMP_ROOT/ignored.log"
check 'ignored case: tracked snapshot committed' '3' "$(git -C "$R9" rev-list --count HEAD)"

# The deploy clone (~/git/code by default) is never snapshotted, even
# with no untracked files: its changes go through a PR (code#12162).
H10="$TMP_ROOT/deploy-home"
R10="$H10/git/code"
new_repo "$R10"
printf 'local edit\n' >>"$R10/tracked.txt"
run_keeper "$H10" "$TMP_ROOT/deploy.log"
check 'deploy-clone case: no snapshot' '1' "$(git -C "$R10" rev-list --count HEAD)"
check 'deploy-clone case: edit left on disk' 'tracked.txt' "$(git -C "$R10" diff --name-only)"
grep -Fq -- 'snapshots are off for this repo' "$TMP_ROOT/deploy.log" ||
  fail 'deploy-clone case: report missing opt-out reason'

# An empty REPO_KEEPER_NO_SNAPSHOT turns the opt-out off again.
REPO_KEEPER_NO_SNAPSHOT='' run_keeper "$H10" "$TMP_ROOT/deploy-off.log"
check 'opt-out disabled: deploy clone snapshots' '2' "$(git -C "$R10" rev-list --count HEAD)"

# code#12520: a CLEAN diverged primary (a rebuild committed a
# flake.lock change on local main while origin/main moved) hands its
# local commits to origin on rebuild/<host>-<short hash> WITHOUT
# moving local main; a second run pushes nothing new; a dirty
# diverged tree pushes nothing.
ORIGIN2_BARE="$TMP_ROOT/origin2.git"
git init -q --bare -b main "$ORIGIN2_BARE"
ADV2="$TMP_ROOT/advancer2"
git clone -q "$ORIGIN2_BARE" "$ADV2"
printf 'lock v1\n' >"$ADV2/flake.lock"
git -C "$ADV2" add -- flake.lock
git -C "$ADV2" commit -q -m initial
git -C "$ADV2" push -q origin main

H11="$TMP_ROOT/diverged-home"
R11="$H11/code"
git clone -q "$ORIGIN2_BARE" "$R11"
printf 'lock v2 (rebuild)\n' >"$R11/flake.lock"
git -C "$R11" commit -q -am 'rebuild: flake.lock update'
printf 'upstream\n' >>"$ADV2/flake.lock"
git -C "$ADV2" commit -q -am upstream
git -C "$ADV2" push -q origin main
local_head_before="$(git -C "$R11" rev-parse HEAD)"
run_keeper "$H11" "$TMP_ROOT/diverged.log"
# The keeper names the branch rebuild/<host>-<short HEAD> from its OWN
# hostname lookup (with a 'host' fallback when the lookup fails). This
# suite must not repeat that lookup to predict the name: the two calls
# are independent, and under load one can fail while the other
# succeeds, leaving the suite expecting rebuild/-<hash> for a branch
# the keeper pushed under a different name (code#17813). Discover the
# pushed branch from the bare origin instead: exactly one rebuild/*
# branch may exist, pointing at the local HEAD.
rbranch="$(git --git-dir="$ORIGIN2_BARE" for-each-ref --format='%(refname:short)' 'refs/heads/rebuild/*')"
check 'diverged case: exactly one rebuild branch pushed' \
  "1" "$(git --git-dir="$ORIGIN2_BARE" for-each-ref 'refs/heads/rebuild/*' | wc -l)"
check 'diverged case: local commits pushed to the rebuild branch' \
  "$local_head_before" "$(git --git-dir="$ORIGIN2_BARE" rev-parse "$rbranch")"
check 'diverged case: local main untouched' \
  "$local_head_before" "$(git -C "$R11" rev-parse main)"
grep -Fq -- "pushed local commits to origin/$rbranch" "$TMP_ROOT/diverged.log" ||
  fail 'diverged case: report missing rebuild-branch push line'

run_keeper "$H11" "$TMP_ROOT/diverged2.log"
check 'diverged case: second run pushes nothing new' \
  "$local_head_before" "$(git --git-dir="$ORIGIN2_BARE" rev-parse "$rbranch")"
grep -Fq -- "already on origin/$rbranch" "$TMP_ROOT/diverged2.log" ||
  fail 'diverged case: second run missing already-pushed line'

H12="$TMP_ROOT/diverged-dirty-home"
R12="$H12/code"
git clone -q "$ORIGIN2_BARE" "$R12"
printf 'lock v3 (rebuild)\n' >"$R12/flake.lock"
git -C "$R12" commit -q -am 'rebuild: flake.lock update'
printf 'upstream again\n' >>"$ADV2/flake.lock"
git -C "$ADV2" commit -q -am 'upstream again'
git -C "$ADV2" push -q origin main
printf 'uncommitted edit\n' >>"$R12/flake.lock"
run_keeper "$H12" "$TMP_ROOT/diverged-dirty.log"
# Same discovery rule as the clean case (code#17813): the dirty tree's
# HEAD must not appear on any rebuild/* branch in the bare origin
# (the one rebuild branch there is the clean case's, at a different
# commit).
dirty_head="$(git -C "$R12" rev-parse HEAD)"
while IFS= read -r ref; do
  [ -n "$ref" ] || continue
  if [ "$(git --git-dir="$ORIGIN2_BARE" rev-parse "$ref")" = "$dirty_head" ]; then
    fail 'diverged-dirty case: dirty tree pushed a rebuild branch'
  fi
done <<EOF_REFS
$(git --git-dir="$ORIGIN2_BARE" for-each-ref --format='%(refname)' 'refs/heads/rebuild/*')
EOF_REFS
grep -Fq -- 'DIVERGED' "$TMP_ROOT/diverged-dirty.log" ||
  fail 'diverged-dirty case: report missing diverged line'

if [ "$failures" -gt 0 ]; then
  echo "$failures failure(s)" >&2
  exit 1
fi
echo 'all laptop-repo-keeper tests passed'
