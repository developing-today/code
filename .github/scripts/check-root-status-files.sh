#!/usr/bin/env bash
# Repo-root status-file guard (#12136).
#
# Fails when a file at the repository root has a name containing
# COMPLETE or SUMMARY (case-insensitive). Those names mark one-shot
# status documents ("implementation complete", slice summaries,
# completion reports) that go stale the moment they land; #12136
# removed 26 of them, plus two helper scripts and a committed chat
# transcript, in PR #13047. Status belongs in the issue tracker or
# under doc/, never as a new root file.
#
# Only the root is guarded: the same names inside a directory (for
# example the pm-stack/opencode-claimant/ copies the issue's evidence
# names) are that directory's own business.
#
# No grandfather list: the removal landed first (this guard is
# stacked on PR #13047), so the invariant holds on the whole tree
# from the day the guard lands. The repo's grandfather-list ratchet
# (check-production-line-limit.sh) exists for violations that take
# many PRs to burn down; here a single already-open PR removes them
# all, so a list would be dead entries the moment #13047 merges.
#
# Argument contract (#3352): the whole command line is the single
# optional positional argument below; anything else is a usage
# error (exit 2) before any work happens.
#
# Usage: check-root-status-files.sh [ROOT]   (default: repo root)
set -euo pipefail

usage_error() {
  echo "Usage: check-root-status-files.sh [ROOT]" >&2
  exit 2
}

[[ $# -le 1 ]] || usage_error
# An explicitly empty or option-like ROOT is unaccounted for, not a
# request for the default root: silently substituting the repo root
# would certify a tree the caller never named (#23670).
if [[ $# -eq 1 && ( -z $1 || $1 == -* ) ]]; then
  usage_error
fi

# Symlink anchor (#24080): resolve the script file before anchoring
# the default ROOT, or a symlinked invocation certifies the decoy
# tree beside the symlink. An explicit ROOT is unchanged.
if [[ $# -eq 1 ]]; then
  ROOT="$1"
else
  script_path="$(readlink -f "${BASH_SOURCE[0]}")" || script_path=""
  if [[ -z $script_path || ! -f $script_path ]]; then
    echo "check-root-status-files: cannot resolve script path: ${BASH_SOURCE[0]}" >&2
    exit 2
  fi
  ROOT="$(cd "$(dirname "$script_path")/../.." && pwd)"
fi

if [ ! -d "$ROOT" ]; then
  printf '::error::root status guard: root not found: %q\n' "$ROOT"
  exit 1
fi

# Capture the listing with find's exit status checked: inside a
# process substitution a failed find (unreadable root) is invisible
# and the guard would pass having checked zero files (#23670).
# Guard the mktemp result before use (#24242): an empty result
# would make the redirect below fail as a misleading "cannot list
# root", and a nonzero mktemp exit would die unnamed under set -e.
listing="$(mktemp)" || listing=""
if [[ -z $listing || ! -f $listing ]]; then
  echo "check-root-status-files: mktemp failed" >&2
  exit 1
fi
trap 'rm -f "$listing"' EXIT
# Every entry type counts (#23801): restricting the scan to regular
# files/symlinks let the banned names evade the guard as a directory
# or FIFO.
if ! find "$ROOT" -mindepth 1 -maxdepth 1 -print0 |
  sort -z >"$listing"; then
  printf '::error::root status guard: cannot list root: %q\n' "$ROOT"
  exit 1
fi

fail=0
checked=0
checked_files=0
while IFS= read -r -d '' file; do
  base="$(basename "$file")"
  lower="${base,,}"
  checked=$((checked + 1))
  if [ -f "$file" ] || [ -L "$file" ]; then
    checked_files=$((checked_files + 1))
  fi
  case "$lower" in
  *complete* | *summary*)
    # %q-quote the basename (#23914): a newline/CR in the name must
    # not forge a verdict line in the log.
    printf '::error::ROOT STATUS FILE %q: root files named *COMPLETE* / *SUMMARY* are one-shot status documents that go stale on landing (#12136). Record the status in the issue tracker or under doc/ instead.\n' "$base"
    fail=1
    ;;
  esac
done <"$listing"

echo "root-status-guard: checked $checked root entries"
if [ "$fail" -ne 0 ]; then
  echo "root-status-guard: FAILED - root status file(s) listed above"
  exit 1
fi
# Vacuous-pass guard (#23747): an existing but empty ROOT is a
# mistyped tree, not a clean repo root. A root holding only
# directories/FIFOs is likewise not a tree this guard can certify.
if [ "$checked_files" -eq 0 ]; then
  printf '::error::root status guard: no root files checked under %q — refusing to certify an empty tree\n' "$ROOT"
  exit 1
fi
echo "root-status-guard: OK"
