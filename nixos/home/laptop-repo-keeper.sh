#!/usr/bin/env bash
# laptop-repo-keeper — hourly sweep that keeps the laptop's git
# primaries healthy (Drew, 2026-10-28; developing-today/code#1723).
#
# For every primary clone it discovers on this machine:
#   - fetches origin (pruning stale refs)
#   - flags tracked files over 25 MiB (report only)
#   - puts the primary back on the default branch when it is clean
#     (a dirty primary on the wrong branch is reported, never forced)
#   - commits tracked-file changes on the default branch —
#     all-or-nothing: a tree containing a secret-shaped tracked
#     path or tracked backup/residue path is reported, never committed.
#     Untracked files are only counted here; the daily
#     laptop-untracked-review classifies them (oversized ones belong
#     to the backup scripts)
#     A snapshot is held (reported, never committed) when untracked
#     files sit beside the tracked edits: those are usually one
#     change, and a tracked-only snapshot pushes half of it to the
#     default branch (2026-11-20, code#12162: server.ts imported a
#     prompts.ts that stayed untracked, breaking main). Repos listed
#     in REPO_KEEPER_NO_SNAPSHOT (default: ~/git/code, the deploy
#     clone pm-git-sync keeps on clean main) are never snapshotted.
#     A snapshot is only ever committed on an up-to-date base: if
#     the primary is behind origin, committing would put it ahead
#     AND behind at once (diverged), after which this keeper can
#     only report it and pm-git-sync can no longer fast-forward —
#     the 2026-11-02 code#4464 divergence. Behind + dirty is
#     reported loudly and left uncommitted for reconciliation.
#   - pulls fast-forward when behind, pushes when ahead; never
#     force-pushes, never merges, never rebases
#   - a CLEAN primary that is ahead AND behind at once (diverged —
#     the code#12520 rebuild case: a rebuild committed a flake.lock
#     change on local main while origin/main moved) is not left
#     stranded: its local commits are pushed to
#     rebuild/<host>-<short HEAD hash> on origin, WITHOUT moving
#     local main. The rebuild-flake-lock workflow opens a PR from
#     that branch and merge-commits it when the diff is flake.lock
#     alone; once merged, the local commit is an ancestor of
#     origin/main and pm-git-sync fast-forwards by itself. A dirty
#     diverged tree pushes nothing. The branch name is a function
#     of the HEAD commit, so a second run pushes nothing new.
# Worktrees are counted for the report but never touched: they are
# the fleet lanes' own workspaces.
#
# Each run writes ~/backups/repo-keeper/last-run.md and echoes the
# same lines to stdout (the journal).
set -u
export GIT_TERMINAL_PROMPT=0
REPORT_DIR="$HOME/backups/repo-keeper"
mkdir -p "$REPORT_DIR"
TS="$(date '+%Y-%m-%d %H:%M %Z')"
SECRET_RE='\.env|secret|credential|\.pem$|\.key$|id_rsa|id_ed25519'
RESIDUE_RE='(^|/)([^/]*\.bak(-[^/]*)?|[^/]*\.backup|[^/]*\.pre-warm[^/]*|resume-build|[^/]*\.resume-build(-[^/]*)?|[^/]*\.mjs\.new)$'
BIG_TRACKED=26214400 # 25 MiB
# Space-separated repo paths the keeper never snapshot-commits in
# (code#12162). Edits there are reported and left on disk.
NO_SNAPSHOT="${REPO_KEEPER_NO_SNAPSHOT-$HOME/git/code}"
declare -A NO_SNAP=()
for p in $NO_SNAPSHOT; do
  NO_SNAP["$(readlink -f "$p" 2>/dev/null || printf '%s' "$p")"]=1
done
LINES=()
say() {
  LINES+=("$1")
  printf '%s\n' "$1"
}

# Discovery (Drew 2026-10-28: the keeper checks ALL repos): every
# primary clone under $HOME to depth 3 — a .git DIRECTORY marks a
# primary (worktrees carry a .git file and stay the lanes' own
# business). Excluded: scratch (~/tmp, ~/backups, trash, caches),
# anything nested inside an already-found repo, and duplicate
# paths to one repo (~/code is a symlink to ~/git/code).
declare -A SEEN=()
REPOS=()
while IFS= read -r gd; do
  d="${gd%/.git}"
  case "$d" in
  "$HOME/tmp" | "$HOME/tmp/"* | "$HOME/backups" | "$HOME/backups/"* | \
    "$HOME/.cache" | "$HOME/.cache/"* | "$HOME/.local/share/Trash" | "$HOME/.local/share/Trash/"* | \
    "$HOME/tools.prelink"*) continue ;;
  esac
  nested=0
  for e in "${REPOS[@]}"; do
    case "$d" in
    "$e"/*) nested=1 ;;
    esac
  done
  [ "$nested" -eq 1 ] && continue
  real="$(readlink -f "$d")"
  [ -n "${SEEN[$real]:-}" ] && continue
  SEEN[$real]=1
  REPOS+=("$d")
done < <(find "$HOME" -maxdepth 3 -name .git -type d 2>/dev/null | sort)

say "# repo-keeper $TS"
for d in "${REPOS[@]}"; do
  name="$(basename "$d")"
  g() { git -C "$d" "$@"; }
  gd="$(g rev-parse --absolute-git-dir 2>/dev/null)"
  if [ -e "$d/.git/index.lock" ] || [ -e "$gd/MERGE_HEAD" ] || [ -d "$gd/rebase-merge" ] || [ -d "$gd/rebase-apply" ]; then
    say "- $name: BUSY (lock/merge/rebase in progress) — skipped"
    continue
  fi
  db="$(g symbolic-ref --short refs/remotes/origin/HEAD 2>/dev/null | sed 's|^origin/||')"
  [ -z "$db" ] && db=main
  has_origin=0
  g remote get-url origin >/dev/null 2>&1 && has_origin=1
  # A repo with no origin (e.g. the local clan-flakes working repos)
  # has no upstream default to align to: whatever branch it is on IS
  # its default — never flag it, never move it.
  if [ "$has_origin" -eq 0 ]; then
    db="$(g branch --show-current)"
    if [ -z "$db" ]; then
      say "- $name: detached HEAD without origin — skipped"
      continue
    fi
  fi
  if [ "$has_origin" -eq 1 ]; then
    timeout 60 git -C "$d" fetch -q --prune origin 2>/dev/null || say "- $name: FETCH FAILED — continuing with local state"
  fi
  br="$(g branch --show-current)"
  dirty="$(g status --porcelain | grep -vc '^??')"
  untracked="$(g ls-files --others --exclude-standard | wc -l)"
  # repo-archive holds git bundles BY DESIGN — its large files are the
  # archive itself, not violations, so it is exempt from this flag.
  if [ "$name" != "repo-archive" ]; then
    big="$(cd "$d" && git ls-files -z | xargs -0 -r stat -c '%s %n' 2>/dev/null | awk -v t="$BIG_TRACKED" '$1 > t {printf "%s (%d MiB); ", $2, $1 / 1048576}')"
    [ -n "$big" ] && say "- $name: LARGE TRACKED FILES: $big"
  fi
  wt="$(g worktree list | wc -l)"
  # Ahead/behind is needed BEFORE the snapshot step (see header):
  # the counts are recomputed after it for the pull/push steps.
  counts="0 0"
  if [ "$has_origin" -eq 1 ]; then
    counts="$(g rev-list --left-right --count "$db...origin/$db" 2>/dev/null || echo '0 0')"
  fi
  read -r ahead behind <<<"$counts"
  if [ "$br" != "$db" ]; then
    if [ "$dirty" -eq 0 ]; then
      if g checkout -q "$db"; then
        say "- $name: primary was on $br (clean) — moved to $db"
        br="$db"
      else
        say "- $name: primary on $br (clean) but checkout of $db failed — left alone"
        continue
      fi
    else
      say "- $name: PRIMARY ON $br with $dirty dirty entries — left alone (needs a human)"
      continue
    fi
  fi
  if [ "$dirty" -gt 0 ]; then
    residue="$(g ls-files | grep -Ei "$RESIDUE_RE" || true)"
    if [ -n "${NO_SNAP[$(readlink -f "$d")]:-}" ]; then
      say "- $name: DIRTY ($dirty tracked entries) NOT committed — snapshots are off for this repo (deploy clone; changes go through a PR, code#12162)"
    elif [ "${behind:-0}" -gt 0 ]; then
      say "- $name: DIRTY ($dirty tracked entries) NOT committed — $behind commit(s) behind origin/$db; a snapshot on a stale base would diverge the primary (code#4464) — reconcile first"
    elif [ -n "$residue" ]; then
      residue_list="$(printf '%s' "$residue" | tr '\n' ' ')"
      say "- $name: TRACKED RESIDUE NOT committed — move these paths to a dated residue directory first: $residue_list"
    # Expand untracked directories so nested secret-shaped paths are checked.
    elif g status --porcelain --untracked-files=all | grep -Eiq "$SECRET_RE"; then
      say "- $name: DIRTY ($dirty tracked entries) NOT committed — secret-shaped path present"
    elif [ "$untracked" -gt 0 ]; then
      say "- $name: DIRTY ($dirty tracked entries) NOT committed — $untracked untracked file(s) beside the edits; a tracked-only snapshot would push half a change (code#12162)"
    elif g add -u && g commit -q -m "repo-keeper: snapshot $name $TS"; then
      say "- $name: committed $dirty tracked entries on $db"
      dirty=0
    else
      say "- $name: COMMIT FAILED ($dirty tracked entries)"
    fi
  fi
  if [ "$untracked" -gt 0 ]; then
    say "- $name: $untracked untracked file(s) — left for the daily review"
  fi
  counts="0 0"
  if [ "$has_origin" -eq 1 ]; then
    counts="$(g rev-list --left-right --count "$db...origin/$db" 2>/dev/null || echo '0 0')"
  fi
  read -r ahead behind <<<"$counts"
  if [ "${behind:-0}" -gt 0 ] && [ "${ahead:-0}" -eq 0 ] && [ "$dirty" -eq 0 ]; then
    if timeout 60 git -C "$d" pull -q --ff-only origin "$db"; then
      say "- $name: pulled $behind commit(s) (fast-forward)"
    else
      say "- $name: PULL FAILED ($behind behind)"
    fi
  elif [ "${behind:-0}" -gt 0 ] && [ "${ahead:-0}" -gt 0 ]; then
    if [ "$dirty" -eq 0 ] && [ "$has_origin" -eq 1 ]; then
      # code#12520: a clean diverged primary (the rebuild flake.lock
      # case) hands its local commits to origin on a rebuild branch
      # instead of stranding them; local main is NOT moved. The
      # branch name derives from the HEAD commit, so re-running is a
      # no-op once origin carries that commit on the branch.
      short_hash="$(g rev-parse --short HEAD 2>/dev/null)"
      host_s="$(hostname -s 2>/dev/null || printf 'host')"
      rbranch="rebuild/${host_s}-${short_hash}"
      remote_head="$(g rev-parse -q --verify "refs/remotes/origin/$rbranch" 2>/dev/null || true)"
      if [ -n "$short_hash" ] && [ "$remote_head" = "$(g rev-parse HEAD)" ]; then
        say "- $name: DIVERGED (ahead $ahead, behind $behind) — local commits already on origin/$rbranch (code#12520)"
      elif [ -n "$short_hash" ] && timeout 60 git -C "$d" push -q origin "HEAD:refs/heads/$rbranch"; then
        say "- $name: DIVERGED (ahead $ahead, behind $behind) — pushed local commits to origin/$rbranch for a flake.lock PR (code#12520); local $db untouched"
      else
        say "- $name: DIVERGED (ahead $ahead, behind $behind) — REBUILD PUSH FAILED to origin/$rbranch — left alone"
      fi
    else
      say "- $name: DIVERGED (ahead $ahead, behind $behind) — left alone"
    fi
  fi
  if [ "${ahead:-0}" -gt 0 ] && [ "$dirty" -eq 0 ] && [ "${behind:-0}" -eq 0 ]; then
    if timeout 60 git -C "$d" push -q origin "$db"; then
      say "- $name: pushed $ahead commit(s)"
    else
      say "- $name: PUSH FAILED ($ahead ahead)"
    fi
  fi
  say "- $name: ok ($db, worktrees: $wt)"
done
printf '%s\n' "${LINES[@]}" >"$REPORT_DIR/last-run.md"
