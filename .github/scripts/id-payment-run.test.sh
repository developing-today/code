#!/usr/bin/env bash
# Usage: id-payment-run.test.sh (no arguments).
# Oracle: only a successful process and exactly one valid report per
# backend for this SHA, run and attempt can pass a payment slot.
set -euo pipefail
if (($#)); then
  printf 'Unexpected argument: %q\n' "$1" >&2
  exit 2
fi
here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export GITHUB_WORKSPACE="$tmp" GITHUB_RUN_ID=123 GITHUB_RUN_ATTEMPT=2 GITHUB_STEP_SUMMARY="$tmp/summary"
export RUNNER_TEMP="$tmp/results"
export PATH="$tmp:$PATH"
cat >"$tmp/git" <<'GIT'
#!/usr/bin/env bash
set -eu
[[ $PWD == "$GITHUB_WORKSPACE/revision-$PAYMENT_FUZZ_COMMIT" && $1 == rev-parse && $2 == HEAD ]]
echo "${OTHER_HEAD:-$PAYMENT_FUZZ_COMMIT}"
GIT
cat >"$tmp/node" <<'NODE'
#!/usr/bin/env bash
set -eu
[[ $1 == --test && $2 == pkgs/id-explorer/test/payment-fuzz.test.mjs ]]
echo "$PAYMENT_FUZZ_COMMIT" >>"$GITHUB_WORKSPACE/log"
for backend in model ledger integrated; do
  file="$RUNNER_TEMP/payment-report-1-$backend.json"
  if [[ $backend == model && $fault == missing ]]; then continue; fi
  jq -nc --arg b "$backend" --arg f "$fault" --arg rev "$PAYMENT_FUZZ_COMMIT" '
    {backend:$b, commit:$rev, runId:"123", runAttempt:"2", failures:0, violations:[], assessmentRequired:false} |
    if $b != "ledger" then .
    elif $f == "attempt" then .runAttempt="1"
    elif $f == "run" then .runId="456"
    elif $f == "wrong" then .commit=("b"*40)
    elif $f == "backend" then .backend="model"
    elif $f == "breach" then .violations=["policy"]
    elif $f == "cases" then .failures=1
    elif $f == "pending" then .assessmentRequired=true
    else . end
  ' >"$file"
  if [[ $backend == ledger && $fault == duplicate ]]; then cp "$file" "$RUNNER_TEMP/payment-report-2-ledger.json"; fi
done
[[ $fault != exit ]]
NODE
chmod +x "$tmp/git" "$tmp/node"
mkdir "$RUNNER_TEMP"
export fault PAYMENT_FUZZ_COMMIT
i=0
for fault in green head missing duplicate backend attempt run wrong breach cases pending exit last; do
  ((++i))
  printf -v PAYMENT_FUZZ_COMMIT '%040d' "$i"
  mkdir "$tmp/revision-$PAYMENT_FUZZ_COMMIT"
  unset OTHER_HEAD
  if [[ $fault == head ]]; then export OTHER_HEAD=wrong; fi
  if bash "$here/id-payment-run.sh" >"$tmp/output" 2>&1; then
    [[ $fault == green || $fault == last ]]
  else
    [[ $fault != green && $fault != last ]]
    if [[ $fault != head ]]; then grep -qF "$PAYMENT_FUZZ_COMMIT" "$GITHUB_STEP_SUMMARY"; fi
  fi
done
[[ $(wc -l <"$tmp/log") -eq $((i - 1)) && $(sort -u "$tmp/log" | wc -l) -eq $((i - 1)) ]]
echo 'Payment slot evidence checks passed'
