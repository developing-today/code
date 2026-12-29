#!/usr/bin/env bash
set -euo pipefail
runner="$(dirname "${BASH_SOURCE[0]}")/id-bench-record.sh"
d="$(mktemp -d)" || exit 1
[[ -n $d && -d $d ]] || exit 1
trap 'rm -rf -- "$d"' EXIT

# Mirror Actions: the step may fail, but the job is allowed to continue
# to a summary. The recorded partial output must never reach comparison.
code=0
bash "$runner" run "$d/bench.txt" bash -c 'echo partial-output; exit 23' || code=$?
test "$code" = 23
test "$(cat "$d/bench.txt")" = partial-output
outcome=success
if ((code)); then outcome=failure; fi
if bash "$runner" report-gate "$outcome" "$d/failure-summary"; then
  echo "failed benchmark reached comparison" >&2
  exit 1
fi
grep -Fq 'no results to compare' "$d/failure-summary"
grep -Fq 'step outcome: failure' "$d/failure-summary"

bash "$runner" run "$d/bench.txt" bash -c 'echo complete-output'
test "$(cat "$d/bench.txt")" = complete-output
bash "$runner" report-gate success "$d/success-summary"
test ! -e "$d/success-summary"
echo ID_BENCH_STATUS_ORACLE_OK
