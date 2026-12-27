#!/usr/bin/env bash
# Keep prompt URL retrieval bounded in each pm-dispatch composite action.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
EXPECTED='curl -fsS --connect-timeout 10 --max-time 60 "$INPUT_PROMPT_URL"'

for action in \
  .github/actions/pm-dispatch-queue/action.yml \
  .github/actions/pm-dispatch-start/action.yml \
  .github/actions/pm-dispatch-task/action.yml; do
  path="$ROOT/$action"
  if ! grep -Fq -- "$EXPECTED" "$path"; then
    echo "FAIL: $action must bound prompt URL retrieval with a 10-second connect timeout and 60-second total timeout" >&2
    exit 1
  fi
  echo "pass: bounded prompt URL retrieval in $action"
done
