#!/usr/bin/env bash
# laptop-autocommit — one tracked-file sweep of one laptop repo
# (Drew, 2026-10-28; developing-today/code#1723). Mirrors the
# sandbox's hatch-autocommit discipline: only files git already
# tracks are committed, only on the repo's default branch, local
# commits are merge-pulled against origin and pushed back, stopping
# loudly only on real conflicts. (2026-10-31 fix: the original never
# pulled at all and swallowed push failures with || true, which
# wedged the laptop hatch-personal primary 2076 commits behind
# origin, invisibly — dezren39/hatch-personal#10.)
set -u
export GIT_TERMINAL_PROMPT=0
d="${1:-}"
[ -n "$d" ] && [ -d "$d/.git" ] || exit 0
[ -e "$d/.git/index.lock" ] && exit 0
# Never finalize a user's live operation (#1807): if a merge, cherry-pick,
# revert, rebase, or multi-step sequencer run is in progress, its staged
# resolutions belong to that operation — committing them here would publish
# an "autocommit:" commit, clear the operation state, and lose the picked
# message. Mirror the keeper BUSY guard (#1771) via the absolute git dir
# (correct for worktrees, where .git is a file). Sequencer state counts as
# busy: a paused cherry-pick/revert sequence is exactly the staged state
# this guard exists to leave alone.
gd="$(git -C "$d" rev-parse --absolute-git-dir 2>/dev/null)"
if [ -n "$gd" ] && { [ -e "$gd/MERGE_HEAD" ] || [ -e "$gd/CHERRY_PICK_HEAD" ] ||
  [ -e "$gd/REVERT_HEAD" ] || [ -d "$gd/rebase-merge" ] ||
  [ -d "$gd/rebase-apply" ] || [ -d "$gd/sequencer" ]; }; then
  exit 0
fi
db="$(git -C "$d" symbolic-ref --short refs/remotes/origin/HEAD 2>/dev/null | sed 's|^origin/||')"
[ -z "$db" ] && db=main
[ "$(git -C "$d" branch --show-current)" = "$db" ] || exit 0
# Oversized-tracked-file guard (code#10559): GitHub rejects files over
# 100 MB, so a tracked file past that limit makes every push fail while
# pack-objects burns the full push timeout re-hashing the blob — and
# this every-minute sweep re-entered that spiral forever (131 MB live
# sqlite, ~10 cores burned per run). Refuse loudly BEFORE staging:
# stat only the files git already reports as modified (cheap; no tree
# scan), name the file and its size, and fail this repo's cycle
# (exit 1, so the unit shows failed) instead of entering a push that
# can never succeed. Untrack or shrink the file to clear it.
autocommit_size_limit=95000000 # ~95 MB, safely under GitHub's 100 MB hard limit
while IFS= read -r -d '' f; do
  sz="$(stat -c %s -- "$d/$f" 2>/dev/null || echo 0)"
  if [ "${sz:-0}" -gt "$autocommit_size_limit" ]; then
    echo "autocommit: OVERSIZED tracked file in $d: $f is $sz bytes (limit $autocommit_size_limit) — refusing to stage/commit; untrack or shrink it (code#10559)" >&2
    exit 1
  fi
done < <(
  git -C "$d" diff --name-only -z
  git -C "$d" diff --cached --name-only -z
)
git -C "$d" add -u || exit 0
# Conflict-marker guard (darwin-nix#2353; parity with the sandbox
# hatch-autocommit marker_guard, hatch-personal#86): refuse to commit
# a staged diff that ADDS merge-conflict-marker lines. Only ADDED
# lines are checked (not whole files): legacy files already carrying
# committed markers (quarantine copies named *.corrupt-*, which keep
# markers as evidence, and generated projection copies under
# workspace/cron.d/ and workspace/agents/*/tasks/, whose bodies may
# quote marker examples) must not wedge every cycle, but no NEW
# marker enters history — a tracked file gaining <<<<<<< / >>>>>>>
# lines here (the 2026-11-28 stash-pop pattern, which poisoned the
# laptop's live opencode config and silently killed every scheduled
# OpenChamber task for a day, code#16546) would otherwise be
# committed and pushed within a minute. Separator pairing: a staged
# bare "=======" added to a file whose STAGED content already
# carries angle markers also aborts (the partial-resolution shape,
# where the angle lines entered history earlier and are not in the
# added set); a bare "=======" in a file with no angle markers is
# legitimate content (dividers, RST headings) and passes. On a hit:
# fail the cycle loudly (exit 1, paths named) BEFORE committing; the
# staged files stay staged, nothing is committed or pushed, and the
# cycle keeps failing until a human resolves or restores the paths.
staged_diff="$(git -C "$d" diff --cached -U0 --no-color)"
marker_files="$(printf '%s\n' "$staged_diff" |
  awk '/^\+\+\+ b\//{f=substr($0,7)} /^\+(<<<<<<< |>>>>>>> )/{print f}' |
  grep -v -e '\.corrupt-' -e '^workspace/cron\.d/' -e '^workspace/agents/.*/tasks/' | sort -u)"
sep_files="$(printf '%s\n' "$staged_diff" |
  awk '/^\+\+\+ b\//{f=substr($0,7)} /^\+=======$/{print f}' |
  grep -v -e '\.corrupt-' -e '^workspace/cron\.d/' -e '^workspace/agents/.*/tasks/' | sort -u)"
if [ -n "$sep_files" ]; then
  while IFS= read -r f; do
    [ -n "$f" ] || continue
    printf '%s\n' "$marker_files" | grep -qxF "$f" && continue
    if git -C "$d" show ":$f" 2>/dev/null | grep -qE '^(<<<<<<< |>>>>>>> )'; then
      marker_files="${marker_files:+$marker_files
}$f"
    fi
  done <<EOF
$sep_files
EOF
fi
if [ -n "$marker_files" ]; then
  echo "autocommit: CONFLICT MARKERS staged in $d: $(printf '%s\n' "$marker_files" | sort -u | paste -sd, -) — refusing to commit; resolve or restore these paths first (darwin-nix#2353)" >&2
  exit 1
fi
# Mass-deletion guard (code#17173; parity with the sandbox
# hatch-autocommit deletion_guard, hatch-personal#144): refuse to
# commit a staged diff whose deletions look like absence, not
# intent. Two triggers: (1) deleted FILE count over
# HATCH_AUTOCOMMIT_MAX_DELETED_FILES (default 100 — a normal tick
# deletes a handful of files at most; the 2026-11-28 incident
# deleted 5,300); (2) deleted LINE count over
# HATCH_AUTOCOMMIT_MAX_DELETED_LINES (default 10000) AND over
# HATCH_AUTOCOMMIT_MAX_DELETED_RATIO (default 20) times the added
# line count (the incident: ~2.19M deleted vs ~59k added). On a
# hit: fail the cycle loudly (exit 1, offending counts named)
# BEFORE committing; the staged files stay staged, nothing is
# committed or pushed. Deliberate large deletions are hand commits
# or PRs — this guard binds only the sweep path.
dg_max_files="${HATCH_AUTOCOMMIT_MAX_DELETED_FILES:-100}"
dg_max_lines="${HATCH_AUTOCOMMIT_MAX_DELETED_LINES:-10000}"
dg_ratio="${HATCH_AUTOCOMMIT_MAX_DELETED_RATIO:-20}"
dg_deleted_files="$(git -C "$d" diff --cached --name-only --diff-filter=D 2>/dev/null | wc -l)"
dg_stats="$(git -C "$d" diff --cached --numstat 2>/dev/null |
  awk '{a+=$1; d+=$2} END {printf "%d %d", a, d}')"
dg_added_lines="${dg_stats% *}"
dg_deleted_lines="${dg_stats#* }"
if [ "${dg_deleted_files:-0}" -gt "$dg_max_files" ]; then
  echo "autocommit: MASS DELETION staged in $d: $dg_deleted_files files deleted (limit $dg_max_files), $dg_deleted_lines lines deleted vs $dg_added_lines added — refusing to commit; if this deletion is deliberate, commit it by hand or via PR (code#17173)" >&2
  exit 1
fi
if [ "${dg_deleted_lines:-0}" -gt "$dg_max_lines" ] && [ "${dg_deleted_lines:-0}" -gt $(( (dg_added_lines + 1) * dg_ratio )) ]; then
  echo "autocommit: MASS DELETION staged in $d: $dg_deleted_lines lines deleted vs $dg_added_lines added (>${dg_ratio}x and >$dg_max_lines lines), $dg_deleted_files files deleted — refusing to commit; if this deletion is deliberate, commit it by hand or via PR (code#17173)" >&2
  exit 1
fi
if ! git -C "$d" diff --cached --quiet; then
  if git -C "$d" commit -q -m "autocommit: $(basename "$d") $(date '+%Y-%m-%d %H:%M')"; then
    echo "autocommit: committed tracked changes in $d"
  else
    echo "autocommit: commit failed in $d"
    exit 0
  fi
fi
# sync: fetch, MERGE-pull when behind (never rebase — divergence
# self-heals as a merge commit), then push. A real merge conflict
# aborts loudly (exit 1, so the systemd unit shows failed) with the
# conflicted paths named; a rejected push likewise fails loudly
# instead of being swallowed. Local commits are always kept.
git -C "$d" fetch -q --no-tags origin "$db" || {
  echo "autocommit: fetch failed in $d (deferred)"
  exit 0
}
behind="$(git -C "$d" rev-list --count "HEAD..@{u}" 2>/dev/null || echo 0)"
if [ "${behind:-0}" -gt 0 ]; then
  stash_before="$(git -C "$d" stash list)"
  if ! git -C "$d" pull -q --no-rebase --autostash origin "$db"; then
    mh="$(git -C "$d" rev-parse --path-format=absolute --git-path MERGE_HEAD)"
    if [ -f "$mh" ]; then
      paths="$(git -C "$d" diff --name-only --diff-filter=U | paste -sd, -)"
      git -C "$d" merge --abort
      [ "$(git -C "$d" stash list)" != "$stash_before" ] && git -C "$d" stash pop -q
      echo "autocommit: MERGE CONFLICT syncing $d — conflicted paths: ${paths:-unknown} — aborted, local commits kept; a human must resolve (hatch-personal#10)"
      exit 1
    fi
    echo "autocommit: pull failed in $d (no merge in progress; deferred)"
    exit 0
  fi
  echo "autocommit: merge-pulled $behind commit(s) in $d"
fi
ahead="$(git -C "$d" rev-list --count "@{u}..HEAD" 2>/dev/null || echo 0)"
if [ "${ahead:-0}" -gt 0 ]; then
  if timeout 60 git -C "$d" push -q origin "$db"; then
    echo "autocommit: pushed $ahead commit(s) in $d"
  else
    echo "autocommit: PUSH FAILED in $d ($ahead commit(s) unpushed)"
    exit 1
  fi
fi
exit 0
