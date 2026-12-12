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
script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
list_file="${1:-$script_dir/id-pr-checks.txt}"
# Argument contract (#3352, #23748): an option-like argument must not
# reach sed as its own flag (--help emitted sed usage as a JSON
# matrix), and a FIFO/missing list file must refuse by name instead
# of hanging or leaking a raw sed error.
if [[ $list_file == -* || ! -f $list_file ]]; then
  echo "::error::id-pr-checks-matrix: list file '$list_file' is not a regular file" >&2
  exit 2
fi

matrix="$(
  sed -e 's/\r$//' -e 's/^[[:space:]]*//' -e 's/[[:space:]]*$//' "$list_file" |
    awk '!/^#/ && NF && !seen[$0]++' |
    jq -R . | jq -cs .
)"
if [[ $matrix == '[]' ]]; then
  echo "::error::id-pr-checks-matrix: $list_file lists no checks; refusing to emit an empty matrix" >&2
  exit 1
fi
printf '%s\n' "$matrix"
