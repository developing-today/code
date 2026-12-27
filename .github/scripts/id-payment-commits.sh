#!/usr/bin/env bash
# Expand the push itself. Never substitute a moving branch for one failed SHA.
set -euo pipefail
sha='^[a-f0-9]{40}$'
[[ $GITHUB_SHA =~ $sha ]]
wip=${PAYMENT_FUZZ_SIGNIFICANT_WIP:-}
if [[ $GITHUB_EVENT_NAME == push ]]; then
  # Event file lists can be absent or truncated. Validate every identity
  # before asking the exact-commit selector to remove unrelated history.
  revisions=$(jq -ec --arg head "$GITHUB_SHA" '
    reduce (.commits[]?.id, $head) as $id ([]; if index($id) == null then . + [$id] else . end) |
    if length > 256 or any(.[]; type != "string" or (test("^[a-f0-9]{40}$")|not))
      then error("invalid or oversized payment matrix") else . end
  ' "$GITHUB_EVENT_PATH")
  revisions=$(python3 -I "$(dirname "$0")/id-payment-scope.py" <<<"$revisions")
elif [[ $GITHUB_EVENT_NAME == workflow_dispatch ]]; then
  [[ $GITHUB_REF == refs/heads/main ]]
  if [[ -n ${FAILURE:-} || -n ${FIX_PR:-} || ${FIXED:-} == true ]]; then
    [[ -z $wip && ${FAILURE:-} =~ ^[a-f0-9]{64}$ && ${FIX_PR:-} =~ ^[1-9][0-9]*$ ]]
  fi
  [[ -z $wip || $wip =~ $sha ]]
  revisions=$(jq -cn --arg commit "${wip:-$GITHUB_SHA}" '[$commit]')
else
  exit 1
fi
printf 'revisions=%s\n' "$revisions"
