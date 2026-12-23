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
grep -Fq 'id-bench-record.sh report-gate "$BENCH_OUTCOME" "$GITHUB_STEP_SUMMARY"' "$workflow"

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

summary="$tmp/summary.txt"
if bash "$repo_root/.github/scripts/id-bench-record.sh" report-gate "$bench_outcome" "$summary"; then
  echo 'report-gate unexpectedly accepted a failed benchmark run' >&2
  exit 1
fi

grep -Fq 'The benchmark run did not complete (step outcome: failure)' "$summary"
! grep -Fq 'No benchmark regressions.' "$summary"
echo 'id-bench pipeline failure regression passed'
