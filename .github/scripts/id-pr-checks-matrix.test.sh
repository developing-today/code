#!/usr/bin/env bash
# Oracle: a cosmetic transformation of the real list must not change JSON.
set -euo pipefail
dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

sed 's/^/  /; s/$/ \r/' "$dir/id-pr-checks.txt" >"$tmp/variant"
expected="$(bash "$dir/id-pr-checks-matrix.sh" "$dir/id-pr-checks.txt")"
actual="$(bash "$dir/id-pr-checks-matrix.sh" "$tmp/variant")"
[[ $expected == "$actual" ]]

printf ' alpha \r\n beta\r\n\talpha\t\r\n # comment\r\n \r\n' >"$tmp/duplicates"
[[ "$(bash "$dir/id-pr-checks-matrix.sh" "$tmp/duplicates")" == '["alpha","beta"]' ]]
echo 'id-pr-checks-matrix normalization passed'

# Boundary (#23702): default list is script-anchored (CWD-independent),
# extra/empty arguments refuse, and an empty list never emits [].
[[ "$(cd "$tmp" && bash "$dir/id-pr-checks-matrix.sh")" == "$expected" ]]
if bash "$dir/id-pr-checks-matrix.sh" "$dir/id-pr-checks.txt" EXTRA >/dev/null 2>&1; then
  echo "FAIL: extra argument should refuse" >&2; exit 1
fi
if bash "$dir/id-pr-checks-matrix.sh" "" >/dev/null 2>&1; then
  echo "FAIL: empty argument should refuse" >&2; exit 1
fi
printf '# only a comment\n \r\n' >"$tmp/empty"
if bash "$dir/id-pr-checks-matrix.sh" "$tmp/empty" >/dev/null 2>&1; then
  echo "FAIL: empty list should refuse" >&2; exit 1
fi
echo 'id-pr-checks-matrix boundary cases passed'

# Boundary (#23748): option-like and FIFO list files refuse with
# exit 2 — --help must never emit sed usage as a JSON matrix, and a
# FIFO must never hang sed.
if bash "$dir/id-pr-checks-matrix.sh" --help >/dev/null 2>&1; then
  echo "FAIL: --help should refuse" >&2; exit 1
fi
mkfifo "$tmp/list.fifo"
if timeout 5 bash "$dir/id-pr-checks-matrix.sh" "$tmp/list.fifo" >/dev/null 2>&1; then
  echo "FAIL: FIFO list file should refuse" >&2; exit 1
fi
if bash "$dir/id-pr-checks-matrix.sh" "$tmp/does-not-exist" >/dev/null 2>&1; then
  echo "FAIL: missing list file should refuse" >&2; exit 1
fi
echo 'id-pr-checks-matrix option/FIFO cases passed'
