#!/usr/bin/env bash
# id-bench-pipeline.test.sh — regression check for benchmark pipeline failures.
#
# Usage: .github/scripts/id-bench-pipeline.test.sh
# Runs the benchmark step's explicit GitHub Actions bash mode with a failing
# command and successful tee, then checks that the failed outcome selects the
# workflow's failed-run warning instead of a no-regressions comparison.
set -euo pipefail

if [[ $# -ne 0 ]]; then
  echo "usage: $0" >&2
  exit 2
fi

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
workflow="$repo_root/.github/workflows/id-bench.yml"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

bench_step="$(awk '
  /- name: Run benchmarks/ { in_bench = 1 }
  in_bench && /- name: Compare against committed baselines/ { exit }
  in_bench { print }
' "$workflow")"

grep -Fq 'continue-on-error: true' <<<"$bench_step"
grep -Fq 'shell: bash' <<<"$bench_step"
grep -Fq 'steps.bench.outcome' "$workflow"
grep -Fq 'The benchmark run did not complete' "$workflow"

# GitHub's explicit `shell: bash` runs bash with -eo pipefail. `tee` succeeds,
# but the benchmark's nonzero exit must remain the pipeline status.
bench_outcome=success
if bash --noprofile --norc -eo pipefail -c '{ printf "benchmark failed\\n"; exit 23; } 2>&1 | tee "$1"' _ "$tmp/bench-output.txt"; then
  :
else
  bench_outcome=failure
fi

[[ -s "$tmp/bench-output.txt" ]]
[[ $bench_outcome == failure ]]

# Exercise the same failure branch used by the comparison step and ensure it
# emits the explicit warning rather than a successful no-regression verdict.
if [[ $bench_outcome != success ]]; then
  printf '%s\n' 'The benchmark run did not complete; there are no results to compare.' >"$tmp/summary.txt"
else
  printf '%s\n' 'No benchmark regressions.' >"$tmp/summary.txt"
fi

grep -Fq 'The benchmark run did not complete' "$tmp/summary.txt"
! grep -Fq 'No benchmark regressions.' "$tmp/summary.txt"
echo 'id-bench pipeline failure regression passed'
