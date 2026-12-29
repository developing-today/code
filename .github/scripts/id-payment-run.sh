#!/usr/bin/env bash
# Usage: id-payment-run.sh (no arguments). Run one batch member once.
set -euo pipefail
if (($#)); then
  printf 'Unexpected argument: %q\n' "$1" >&2
  exit 2
fi
[[ $PAYMENT_FUZZ_COMMIT =~ ^[0-9a-f]{40}$ ]]
cd "$GITHUB_WORKSPACE/revision-$PAYMENT_FUZZ_COMMIT"
[[ $(git rev-parse HEAD) == "$PAYMENT_FUZZ_COMMIT" ]]
dest="$RUNNER_TEMP/payment-$PAYMENT_FUZZ_COMMIT"
mkdir "$dest"
status=0
RUNNER_TEMP="$dest" node --test pkgs/id-explorer/test/payment-fuzz.test.mjs || status=1
shopt -s nullglob
for backend in model ledger integrated; do
  files=("$dest"/payment-report-*-"$backend".json)
  if ((${#files[@]} != 1)); then
    echo "::error::Expected one $backend report for $PAYMENT_FUZZ_COMMIT. Check harness compatibility before assessing transaction results."
    status=1
    continue
  fi
  jq -es --arg sha "$PAYMENT_FUZZ_COMMIT" --arg backend "$backend" \
    --arg run "$GITHUB_RUN_ID" --arg attempt "$GITHUB_RUN_ATTEMPT" '
      length == 1 and (.[0] | .commit == $sha and .backend == $backend and
      .runId == $run and .runAttempt == $attempt and .assessmentRequired == false and
      .failures == 0 and .violations == [])
    ' "${files[0]}" >/dev/null || status=1
done
if ((status)); then
  echo "::error::Assessment required for $PAYMENT_FUZZ_COMMIT. See #32587 and the attached distributions."
  echo "Record the assessment for $GITHUB_RUN_ID/$GITHUB_RUN_ATTEMPT/$PAYMENT_FUZZ_COMMIT on #32587." >>"$GITHUB_STEP_SUMMARY"
fi
exit "$status"
