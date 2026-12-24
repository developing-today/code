#!/usr/bin/env bash
# Emit the ordered matrix, using the guard's list normalization. The guard
# rejects duplicates; collapse them here as a defensive measure as well.
set -euo pipefail

# Boundary (#23702): anchor the default list to this script's directory
# (as check-id-pr-checks.sh anchors to the repo root), refuse extra/empty
# arguments, and never emit a vacuous [] matrix for an empty list.
if [[ $# -gt 1 ]]; then
  echo "::error::id-pr-checks-matrix: expected at most one list-file argument" >&2
  exit 2
fi
if [[ $# -eq 1 && -z $1 ]]; then
  echo "::error::id-pr-checks-matrix: list-file argument must not be empty" >&2
  exit 2
fi
# Resolve symlinks before anchoring (#23967): dirname of the
# invocation path is the symlink's tree, not this script's tree, so a
# symlinked invocation would certify the wrong tree.
script_path="$(readlink -f "${BASH_SOURCE[0]}")" || script_path=""
if [[ -z $script_path ]]; then
  echo "::error::id-pr-checks-matrix: cannot resolve script path: ${BASH_SOURCE[0]}" >&2
  exit 2
fi
script_dir="$(cd "$(dirname "$script_path")" && pwd)"
list_file="${1:-$script_dir/id-pr-checks.txt}"
# Argument contract (#3352, #23748): an option-like argument must not
# reach sed as its own flag (--help emitted sed usage as a JSON
# matrix), and a FIFO/missing list file must refuse by name instead
# of hanging or leaking a raw sed error.
if [[ $list_file == -* || ! -f $list_file ]]; then
  echo "::error::id-pr-checks-matrix: list file '$list_file' is not a regular file" >&2
  exit 2
fi

entries="$(
  sed -e 's/\r$//' -e 's/^[[:space:]]*//' -e 's/[[:space:]]*$//' "$list_file" |
    awk '!/^#/ && NF'
)"
# A duplicated or misshapen token must not silently become a
# different CI matrix than the list names (check-id-pr-checks.sh
# likewise treats duplicates as an error).
if [[ -n $entries ]]; then
  while IFS= read -r entry; do
    if [[ ! $entry =~ ^[a-z0-9]+(-[a-z0-9]+)*$ ]]; then
      echo "::error::id-pr-checks-matrix: invalid check name '$entry' in $list_file" >&2
      exit 1
    fi
  done <<<"$entries"
  duplicates="$(printf '%s\n' "$entries" | sort | uniq -d)"
  if [[ -n $duplicates ]]; then
    echo "::error::id-pr-checks-matrix: duplicate check name(s) in $list_file: $(printf '%s' "$duplicates" | tr '\n' ' ')" >&2
    exit 1
  fi
fi
matrix="$(printf '%s' "$entries" | jq -R . | jq -cs .)"
if [[ $matrix == '[]' ]]; then
  echo "::error::id-pr-checks-matrix: $list_file lists no checks; refusing to emit an empty matrix" >&2
  exit 1
fi
printf '%s\n' "$matrix"
