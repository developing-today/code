#!/usr/bin/env bash
# pm-git-sync — keep the laptop's primary code clone on a clean, current
# main (Drew, 2026-10-27).
#
# This is the repo copy of the script (pm-stack/scripts/); the pm-git-sync
# user unit is declared in nixos/services/pm-stack and runs the packaged
# copy from the Nix store (pkgs/pm-git-sync). The pre-NixOS hand copy at
# ~/tools/pm-git-sync.sh is retired — do not edit it; edit this one.
#
# Deploy model (2026-11-10, code#8171): the PM services (pm-projector,
# pm-aggregator, pm-dispatch) are Nix packages built from this repo
# (pkgs/pm-*) and run from the store. Code changes deploy by merge ->
# nixos-rebuild switch, NOT by pulling this clone and restarting units.
# Until 2026-11-10 this script also restarted those services when their
# subtree changed, running dependency steps first and retrying failed
# redeploys until they landed (#2391); that machinery — and its harness
# pm-git-sync.test.sh — retired with the checkout-run model, so a pull
# here never restarts a PM service.
#
# What remains is the clone hygiene the rest of the fleet relies on:
# - If the clone is not on main, or has any tracked modification
#   (staged or not), FAIL LOUDLY (journal) naming the dirty paths and do
#   NOT pull. A human/agent resolves that first; this service never
#   stashes, commits, or discards anything.
# - Untracked (not ignored) files are MOVED ASIDE, not left to block the
#   pull (2026-11-20): each one goes to
#   $PM_GIT_SYNC_QUARANTINE/<UTC stamp>/<same relative path>
#   (default ~/backups/pm-git-sync-quarantine), and every move is logged.
#   Agents and scheduled sessions whose cwd is this clone kept dropping
#   ledgers, logs and dashboards here (#5209, #5389, #5562, #8170, and
#   three stalls on 2026-11-17/19/20), and every one stopped the laptop
#   behind main until someone moved the file by hand. A moved file
#   keeps its content and mtime in the quarantine folder.
# - Registered worktrees are NEVER moved aside (#32978): a worktree
#   inside this clone (lane campaigns keep them under .worktrees/) is
#   another checkout, not stray files. Before this exclusion the move
#   swallowed whole worktree trees — 21G of active lane checkouts in
#   one pass on 2026-12-26. Untracked paths inside a registered
#   worktree (from git worktree list, collected below) and anything
#   under the .worktrees/ root are skipped, and .worktrees/ is in the
#   repo .gitignore as a second line of defence.
# - Quarantine entries are kept for a bounded time (#32978): at the
#   end of every successful run, stamp directories older than
#   $PM_GIT_SYNC_QUARANTINE_RETENTION_DAYS (default 30) are deleted,
#   each deletion logged. Before this policy the quarantine only ever
#   grew — "nothing is deleted" was the whole retention policy.
# - A single run whose moves total more than
#   $PM_GIT_SYNC_QUARANTINE_ALERT_BYTES (default 1073741824 = 1 GiB)
#   logs an ALERT naming the total and the largest paths moved
#   (#32978): a multi-gigabyte move is never routine.
# - Empty commits that only this clone has are MOVED ASIDE when they
#   are what stops the pull (2026-11-22). A system rebuild leaves an
#   empty "<host> <generation>" marker commit on this clone's main
#   (lib/rebuild-*.sh) and does not push it. Once origin has moved too,
#   main is ahead and behind at once and can never fast-forward again:
#   on 2026-11-22 that left the laptop two hours and 28 merges behind
#   with nothing deployed and nobody told. When every commit that only
#   this clone has changes no file and is not a merge, each is kept
#   under a tag rebuild-marker/<its subject> and main is moved to
#   origin/main (the same thing done by hand in #2496). Nothing is
#   lost: the commits stay reachable from their tags, and the tree was
#   already clean. A local commit that changes a file still fails
#   loudly and moves nothing: that one needs a person or an agent.
# - Otherwise git fetch + git pull --ff-only.
set -uo pipefail
# Argument contract (#3352): this script takes no command-line
# arguments; anything given is a usage error before any work runs.
if [ "$#" -gt 0 ]; then
  echo "pm-git-sync: unexpected argument '$1'; usage: pm-git-sync (set the clone with PM_GIT_SYNC_REPO)" >&2
  exit 2
fi
REPO="${PM_GIT_SYNC_REPO:-$HOME/git/code}"
cd "$REPO" || {
  echo "pm-git-sync: ALERT (#12520) FAIL cannot cd $REPO — not pulling; merged changes stop deploying until this is resolved"
  exit 1
}
# Quarantine knobs (#32978): how long a quarantine entry is kept, and
# how large one run's moves may get before they are alerted on. Both
# are read once here so a bad value is named before any work runs; a
# bad value disables just that feature for the run, never the sync.
QUARANTINE_ROOT="${PM_GIT_SYNC_QUARANTINE:-$HOME/backups/pm-git-sync-quarantine}"
RETENTION_DAYS="${PM_GIT_SYNC_QUARANTINE_RETENTION_DAYS:-30}"
ALERT_BYTES="${PM_GIT_SYNC_QUARANTINE_ALERT_BYTES:-1073741824}"
case "$RETENTION_DAYS" in
'' | *[!0-9]*)
  echo "pm-git-sync: WARNING PM_GIT_SYNC_QUARANTINE_RETENTION_DAYS='$RETENTION_DAYS' is not a non-negative integer; quarantine pruning is disabled for this run"
  RETENTION_DAYS=""
  ;;
esac
case "$ALERT_BYTES" in
'' | *[!0-9]*)
  echo "pm-git-sync: WARNING PM_GIT_SYNC_QUARANTINE_ALERT_BYTES='$ALERT_BYTES' is not a non-negative integer; the large-move alert is disabled for this run"
  ALERT_BYTES=""
  ;;
esac
# Delete quarantine stamp directories older than the retention age.
# Only directories this script creates (named <UTC stamp>-<pid>) are
# eligible; anything else in the root is left alone. Every deletion is
# logged; a failure is a warning, never a failed sync.
prune_quarantine() {
  [ -n "$RETENTION_DAYS" ] || return 0
  [ -d "$QUARANTINE_ROOT" ] || return 0
  local now cutoff entry name mtime size
  now="$(date +%s)"
  cutoff=$((now - RETENTION_DAYS * 86400))
  for entry in "$QUARANTINE_ROOT"/*; do
    [ -d "$entry" ] || continue
    name="$(basename "$entry")"
    case "$name" in
    [0-9][0-9][0-9][0-9][0-9][0-9][0-9][0-9]T[0-9][0-9][0-9][0-9][0-9][0-9]Z-*) ;;
    *) continue ;;
    esac
    mtime="$(stat -c %Y -- "$entry" 2>/dev/null || echo 0)"
    case "$mtime" in '' | *[!0-9]*) continue ;; esac
    [ "$mtime" -lt "$cutoff" ] || continue
    size="$(du -sb -- "$entry" 2>/dev/null | cut -f1)"
    if rm -rf -- "$entry"; then
      echo "pm-git-sync: pruned quarantine entry $name (${size:-unknown} bytes, older than $RETENTION_DAYS days)"
    else
      echo "pm-git-sync: WARNING could not prune quarantine entry $entry — it stays for the next run"
    fi
  done
  return 0
}
# A second registered worktree on main can hold the shared deploy branch
# away from the primary clone. Report it on every timer cycle so the
# condition is visible in the journal without changing the sync decision.
# The configured path must be the clone's top level itself. A
# subdirectory of some other checkout (or a plain directory inside
# one) would otherwise sync that other clone: fetch, quarantine
# its untracked files, and move its main (#12520).
toplevel="$(git rev-parse --show-toplevel 2>/dev/null || true)"
if [ -z "$toplevel" ] || [ "$(cd "$toplevel" 2>/dev/null && pwd -P)" != "$(pwd -P)" ]; then
  echo "pm-git-sync: ALERT (#12520) FAIL $REPO is not the top level of a git clone (toplevel: ${toplevel:-none}) — not pulling; merged changes stop deploying until this is resolved"
  exit 1
fi
primary_worktree="$(pwd -P)"
worktree_path=""
all_worktrees=()
# -z: a worktree path may contain a newline, which the plain
# porcelain form would split into forged journal lines and a
# mis-associated branch record (#12520). %q keeps the alert one line.
while IFS= read -r -d '' line; do
  case "$line" in
  "worktree "*)
    worktree_path="${line#worktree }"
    all_worktrees+=("$worktree_path")
    ;;
  "branch refs/heads/main")
    if [ "$worktree_path" != "$primary_worktree" ]; then
      printf 'pm-git-sync: ALERT (#8170) registered worktree holds main: %q\n' "$worktree_path"
    fi
    ;;
  "") worktree_path="" ;;
  esac
done < <(git worktree list --porcelain -z)
# Repo-relative prefixes whose untracked files are never this clone's
# strays (#32978): every registered worktree inside the clone, plus
# the .worktrees/ root itself (a lane worktree can sit there briefly
# before it is registered, and a registration can outlive its tree).
worktree_prefixes=(".worktrees")
for wt in "${all_worktrees[@]}"; do
  case "$wt" in
  "$primary_worktree") ;;
  "$primary_worktree"/*) worktree_prefixes+=("${wt#"$primary_worktree"/}") ;;
  esac
done
in_worktree() {
  local p="$1" prefix
  for prefix in "${worktree_prefixes[@]}"; do
    case "$p" in
    "$prefix" | "$prefix"/*) return 0 ;;
    esac
  done
  return 1
}
# Read newline-separated repo-relative paths on stdin; print those
# that are not inside a registered worktree.
filter_non_worktree() {
  local p
  while IFS= read -r p; do
    in_worktree "$p" || printf '%s\n' "$p"
  done
}
# git status counterpart of filter_non_worktree: drop lines whose
# path is a worktree prefix or under one (status collapses a nested
# worktree to a single "?? <dir>/" entry).
filter_status() {
  local line p
  while IFS= read -r line; do
    p="${line:3}"
    case "$p" in
    '"'*)
      p="${p#\"}"
      p="${p%\"}"
      ;;
    esac
    p="${p%/}"
    in_worktree "$p" || printf '%s\n' "$line"
  done
}
branch="$(git branch --show-current)"
if [ -z "$branch" ]; then
  # Detached HEAD (#13126 aggravator, 2026-11-23): a lane verification
  # checkout left the primary clone detached, which would have kept
  # sync from advancing even after the divergence cleared. Name it as
  # detached, with the commit, instead of reporting an empty branch.
  echo "pm-git-sync: ALERT (#12520) FAIL $REPO is on a detached HEAD at $(git log -1 --format='%h %s'), not main — not pulling; merged changes stop deploying until this is resolved"
  exit 1
fi
if [ "$branch" != "main" ]; then
  echo "pm-git-sync: ALERT (#12520) FAIL $REPO is on branch '$branch', not main — not pulling; merged changes stop deploying until this is resolved"
  exit 1
fi
dirty="$(git status --porcelain --untracked-files=no)"
if [ -n "$dirty" ]; then
  echo "pm-git-sync: ALERT (#12520) FAIL $REPO working tree is dirty — not pulling; merged changes stop deploying until this is resolved. Dirty paths:"
  echo "$dirty"
  exit 1
fi
# An untracked .gitignore holds ignore rules for the files beside it;
# moving it would turn those ignored files into untracked ones. Refuse as
# before and let a human/agent decide what that ignore file is for.
untracked_ignores="$(git ls-files --others --exclude-standard -- ':(glob)**/.gitignore' | filter_non_worktree)"
if [ -n "$untracked_ignores" ]; then
  echo "pm-git-sync: ALERT (#12520) FAIL $REPO has untracked .gitignore file(s) — not moving or pulling; merged changes stop deploying until this is resolved:"
  echo "$untracked_ignores"
  exit 1
fi
if [ -n "$(git ls-files --others --exclude-standard | filter_non_worktree | head -n 1)" ]; then
  qdir="$QUARANTINE_ROOT/$(date -u +%Y%m%dT%H%M%SZ)-$$"
  moved=0
  moved_bytes=0
  moved_sizes=()
  skipped=0
  while IFS= read -r -d '' path; do
    # A registered worktree's files are that checkout's own business
    # (#32978): count them and leave every one in place.
    if in_worktree "$path"; then
      skipped=$((skipped + 1))
      continue
    fi
    size="$(stat -c %s -- "$path" 2>/dev/null || echo 0)"
    case "$size" in '' | *[!0-9]*) size=0 ;; esac
    moved_bytes=$((moved_bytes + size))
    moved_sizes+=("$size $path")
    dest="$qdir/$path"
    # The quarantine path is predictable (stamp + pid): a pre-planted
    # symlink at the root, the stamp dir, or any destination directory
    # component would redirect the move outside the quarantine. Refuse
    # instead of following it.
    dest_dir="$(dirname "$dest")"
    prefix="$QUARANTINE_ROOT"
    symlink_found=""
    if [ -L "$prefix" ] || [ -L "$qdir" ]; then
      symlink_found=1
    else
      rel_dir="${dest_dir#"$qdir"}"
      rel_dir="${rel_dir#/}"
      if [ -n "$rel_dir" ] && [ "$rel_dir" != "." ]; then
        prefix="$qdir"
        IFS='/' read -r -a components <<<"$rel_dir"
        for component in "${components[@]}"; do
          prefix="$prefix/$component"
          if [ -L "$prefix" ]; then
            symlink_found=1
            break
          fi
        done
      fi
    fi
    if [ -n "$symlink_found" ]; then
      printf 'pm-git-sync: ALERT (#12520) FAIL quarantine destination for untracked %q passes through a symlink (%q) — not moving or pulling; merged changes stop deploying until this is resolved\n' "$path" "$dest_dir"
      exit 1
    fi
    if ! mkdir -p "$dest_dir" || ! mv -n -- "$path" "$dest" || [ -e "$path" ] || [ -L "$path" ]; then
      printf 'pm-git-sync: ALERT (#12520) FAIL could not move untracked %q to %q — not pulling; merged changes stop deploying until this is resolved\n' "$path" "$dest"
      exit 1
    fi
    # %q: an untracked filename containing a newline must not forge
    # extra journal lines (e.g. a fake "ok" line) when it is logged.
    printf 'pm-git-sync: moved untracked %q -> %q\n' "$path" "$dest"
    moved=$((moved + 1))
  done < <(git ls-files --others --exclude-standard -z)
  echo "pm-git-sync: moved $moved untracked file(s) ($moved_bytes bytes) out of $REPO into $qdir"
  if [ "$skipped" -gt 0 ]; then
    echo "pm-git-sync: left $skipped untracked file(s) inside registered worktrees in place (#32978)"
  fi
  if [ -n "$ALERT_BYTES" ] && [ "$moved_bytes" -gt "$ALERT_BYTES" ]; then
    # <4> is the journal priority prefix (warning): a move this large
    # must surface above the routine per-file lines.
    echo "<4>pm-git-sync: ALERT (#32978) one quarantine move took $moved file(s), $moved_bytes bytes, over the $ALERT_BYTES-byte alert threshold; largest moved paths:"
    printf '%s\n' "${moved_sizes[@]}" | sort -rn | head -n 5 | sed 's/^/pm-git-sync:   /'
  fi
  if [ -n "$(git status --porcelain | filter_status)" ]; then
    echo "pm-git-sync: ALERT (#12520) FAIL $REPO still dirty after moving untracked files — not pulling; merged changes stop deploying until this is resolved. Dirty paths:"
    git status --porcelain | filter_status
    exit 1
  fi
fi
if ! git fetch origin --quiet; then
  echo "pm-git-sync: ALERT (#12520) FAIL git fetch origin in $REPO — not pulling; merged changes stop deploying until this is resolved"
  exit 1
fi
current="$(git rev-parse HEAD)"
remote="$(git rev-parse origin/main)"
if [ "$current" = "$remote" ]; then
  echo "pm-git-sync: ok clean main, up to date at $current"
  prune_quarantine
  exit 0
fi
ahead="$(git rev-list --count origin/main..HEAD)"
behind="$(git rev-list --count HEAD..origin/main)"
if [ "$ahead" -gt 0 ] && [ "$behind" -gt 0 ]; then
  # Ahead and behind at once: a fast-forward is impossible. Only empty,
  # single-parent commits are moved aside; anything else is refused
  # before a single tag is written.
  while IFS= read -r commit; do
    parents="$(git rev-list --parents -n 1 "$commit" | wc -w)"
    if [ "$parents" -ne 2 ] || [ "$(git rev-parse "$commit^{tree}")" != "$(git rev-parse "$commit^^{tree}")" ]; then
      echo "pm-git-sync: ALERT (#12520) $REPO main is diverged: $ahead commit(s) origin does not have, $behind behind origin/main — not pulling; a person or agent must land or move the local commit(s):"
      git log --oneline origin/main..HEAD
      echo "pm-git-sync: ALERT (#12520) FAIL commit $(git log -1 --format='%h %s' "$commit") changes files or is a merge; it is not moved aside."
      exit 1
    fi
  done < <(git rev-list origin/main..HEAD)
  while IFS= read -r commit; do
    slug="$(git log -1 --format=%s "$commit" | tr -c 'A-Za-z0-9\n' '-' | cut -c1-60)"
    # A tag name already keeping another commit is never force-moved:
    # that commit would lose its only ref. Walk slug -> short sha ->
    # full sha, and refuse (main unmoved) if every name is taken.
    tag=""
    for candidate in "rebuild-marker/${slug:-marker}" "rebuild-marker/$(git rev-parse --short=12 "$commit")" "rebuild-marker/$commit"; do
      git check-ref-format "refs/tags/$candidate" || continue
      if git rev-parse -q --verify "refs/tags/$candidate" >/dev/null; then
        [ "$(git rev-parse "refs/tags/$candidate^{commit}")" = "$commit" ] && tag="$candidate" && break
        continue
      fi
      # Creation can still fail when the name is free but blocked,
      # e.g. a refs/tags/rebuild-marker/<slug>/sub tag makes the
      # slug a directory/file conflict. Walk to the next candidate
      # instead of failing with main unmoved.
      if git tag "$candidate" "$commit" >/dev/null 2>&1; then
        tag="$candidate"
        break
      fi
    done
    if [ -z "$tag" ]; then
      echo "pm-git-sync: ALERT (#12520) FAIL every rebuild-marker tag name for $(git log -1 --format='%h %s' "$commit") already keeps another commit or cannot be created — main not moved"
      exit 1
    fi
    if [ "$(git rev-parse "refs/tags/$tag^{commit}")" != "$commit" ]; then
      echo "pm-git-sync: ALERT (#12520) FAIL could not keep $(git log -1 --format='%h %s' "$commit") under tag $tag — main not moved"
      exit 1
    fi
    echo "pm-git-sync: kept empty commit $(git log -1 --format='%h "%s"' "$commit") under tag $tag"
  done < <(git rev-list --reverse origin/main..HEAD)
  # A rebuild commits here whenever it likes and does not coordinate
  # with this service. Main is moved only if it is still where it was
  # when its commits were looked at; otherwise nothing is moved and the
  # next run looks again.
  if [ "$(git rev-parse HEAD)" != "$current" ]; then
    echo "pm-git-sync: ALERT (#12520) FAIL $REPO main moved while this ran (was $current) — main not moved; the next run looks again"
    exit 1
  fi
  # --keep refuses to touch a file with local changes; there are none.
  if ! git reset --quiet --keep origin/main || [ "$(git rev-parse HEAD)" != "$remote" ]; then
    echo "pm-git-sync: ALERT (#12520) FAIL could not move main to origin/main after keeping $ahead empty commit(s) — check $REPO"
    exit 1
  fi
  # And if a commit landed in the instant between that look and the
  # move, it is no longer on main. It is never left unreachable: it is
  # kept under a tag, and this run fails so that someone looks at it.
  moved_from="$(git rev-parse -q --verify ORIG_HEAD || true)"
  if [ -n "$moved_from" ] && [ "$moved_from" != "$current" ]; then
    # Same rule as the marker tags above: a name already keeping
    # another commit is never force-moved. Walk short sha -> full
    # sha; if both are taken, say so instead of orphaning a commit.
    tag=""
    for candidate in "rebuild-marker/unexpected-$(git rev-parse --short=12 "$moved_from")" "rebuild-marker/unexpected-$moved_from"; do
      if git rev-parse -q --verify "refs/tags/$candidate" >/dev/null; then
        [ "$(git rev-parse "refs/tags/$candidate^{commit}")" = "$moved_from" ] && tag="$candidate" && break
        continue
      fi
      git tag "$candidate" "$moved_from" >/dev/null && tag="$candidate" && break
    done
    if [ -n "$tag" ]; then
      echo "pm-git-sync: ALERT (#12520) FAIL a commit landed on main while it was being moved: $(git log -1 --format='%h "%s"' "$moved_from") is kept under tag $tag and is NOT on main — check it"
    else
      echo "pm-git-sync: ALERT (#12520) FAIL a commit landed on main while it was being moved: $(git log -1 --format='%h "%s"' "$moved_from") could not be kept under a tag (both names keep other commits) and is NOT on main — check it"
    fi
    exit 1
  fi
  echo "pm-git-sync: moved $ahead empty commit(s) aside; updated $current -> $remote"
  prune_quarantine
  exit 0
fi
if [ "$ahead" -gt 0 ] && [ "$behind" -eq 0 ]; then
  # Ahead only (#12520): the hourly keeper pushes these, so this is not
  # a failure -- but it must not read as a plain successful update.
  # Name the commits in the journal every cycle until they land, so a
  # keeper that stopped pushing is visible instead of silent.
  echo "pm-git-sync: ALERT (#12520) $REPO main is $ahead commit(s) ahead of origin/main and not behind; the hourly keeper should push:"
  git log --oneline origin/main..HEAD
  prune_quarantine
  exit 0
fi
if ! git pull --ff-only origin main; then
  echo "pm-git-sync: ALERT (#12520) FAIL git pull --ff-only $current -> $remote in $REPO — merged changes stop deploying until this is resolved"
  exit 1
fi
echo "pm-git-sync: updated $current -> $(git rev-parse HEAD)"
prune_quarantine
