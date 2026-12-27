#!/usr/bin/env bash
# Usage: id-payment-commits.sh (no arguments). Output the recorder inventory
# and an ordered matrix of at most 256 groups. No revision is retried.
set -euo pipefail
if (($#)); then
  printf 'Unexpected argument: %q\n' "$1" >&2
  exit 2
fi
sha='^[a-f0-9]{40}$'
[[ $GITHUB_SHA =~ $sha ]]
wip=${PAYMENT_FUZZ_SIGNIFICANT_WIP:-}
if [[ $GITHUB_EVENT_NAME == push ]]; then
  # Reject inconsistent or truncated push evidence. Never turn an unknown
  # range into a green tip-only run. GitHub sends up to 2048 push commits.
  revisions=$(jq -ec --arg head "$GITHUB_SHA" '
    if (.commits | type) != "array" or (.commits | length) > 2048 or
       (has("size") and .size != (.commits | length))
      then error("missing or incomplete payment push inventory") else . end |
    [.commits[].id, $head]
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
# Keep scalar matrix entries. A named step and a separate artifact in each
# slot give the assessor an exact SHA even when a sibling fails (#32972).
matrix=$(jq -ec '
  if length < 1 or length > 2048 then error("invalid payment group count") else . end |
  {include: [range(0; length; 8) as $offset |
    .[$offset:$offset+8] |
    {label: (if length == 1 then "simulate (\(.[0]))"
             else "simulate group \($offset/8+1)" end)} +
    (to_entries | map({key: ("slot" + (.key|tostring)), value}) | from_entries)
  ]}
' <<<"$revisions")
printf 'revisions=%s\nmatrix=%s\n' "$revisions" "$matrix"
