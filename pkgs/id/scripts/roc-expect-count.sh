#!/usr/bin/env bash
# Usage: bash scripts/roc-expect-count.sh TARGET EXPECTED
# Run a trusted local Roc fixture with the pinned compiler and require one
# positive exact expectation total. Imported modules can contribute expects.
set -euo pipefail

if [[ $# -ne 2 || ! ${2:-} =~ ^[1-9][0-9]*$ ]]; then
  echo "usage: roc-expect-count.sh TARGET POSITIVE_EXPECTED_COUNT" >&2
  exit 2
fi

script_path="$(readlink -f -- "$0")"
root="$(dirname "$script_path")/.."
target="$(readlink -f -- "$1")"
if [[ ! -f "$target" ]]; then
  echo "roc-expect-count: target must be an existing local file" >&2
  exit 2
fi

pinned="$(cat "$root/nix/roc-version")"
actual="$(LC_ALL=C roc version)"
if [[ "$actual" != "Roc compiler version $pinned" ]]; then
  echo "roc-expect-count: expected pinned Roc compiler $pinned" >&2
  exit 2
fi

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
LC_ALL=C NO_COLOR=1 roc test "$target" 2>&1 | tee "$work/log"

# Check compiler summary, not arbitrary substrings or merely process exit.
# Zero totals and multiple summary lines cannot be mistaken for proof.
count="$(awk '
  /^All \([0-9]+\) tests passed( in .+)?[.]$/ {
    line = $0
    sub(/^All \(/, "", line)
    sub(/\).*/, "", line)
    number = line
    summaries++
  }
  END { if (summaries == 1) print number }
' "$work/log")"
if [[ "$count" != "$2" ]]; then
  echo "roc-expect-count: expected $2 tests, got ${count:-no unique summary}" >&2
  exit 1
fi

printf 'ROC_EXPECT_COUNT_OK=%s\n' "$count"
