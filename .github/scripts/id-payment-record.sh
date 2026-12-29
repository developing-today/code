#!/usr/bin/env bash
# Main's trusted checkout imports inert, validated JSON only. Never run WIP
# code in this job, or stage anything except the corpus in the new worktree.
set -euo pipefail
[[ $GITHUB_REPOSITORY == developing-today/code && $GITHUB_REF == refs/heads/main ]]
[[ $GITHUB_RUN_ID =~ ^[0-9]+$ && $GITHUB_RUN_ATTEMPT =~ ^[0-9]+$ && $GITHUB_SHA =~ ^[0-9a-f]{40}$ ]]
[[ $GITHUB_EVENT_NAME == push || $GITHUB_EVENT_NAME == workflow_dispatch ]]
[[ $SIMULATION == failure || $SIMULATION == success ]]
run="$GITHUB_RUN_ID/attempts/$GITHUB_RUN_ATTEMPT"
url="https://github.com/developing-today/code/actions/runs/$run"
branch="graph/32587-corpus-$GITHUB_RUN_ID-$GITHUB_RUN_ATTEMPT"
tree="$RUNNER_TEMP/corpus-pr"
git worktree add -b "$branch" "$tree" HEAD
cd "$tree"
dir=pkgs/id-explorer/test/payment-fuzz
corpus="$dir/corpus.jsonl"
body="Recorded by $url. Refs #32587. Inspect the original measurements and replay before merging."
status=0

# Report pending assessments independently of case ingestion and PR linking.
# A broken revision must not erase the other commits' evidence.
post_inventory() {
  local heading="Assessment pending for $url. Record the cause, evidence and remedy for each occurrence. Inspect non-simulator failures and missing reports too. No retry or automatic reclassification."
  gh issue comment 32587 --body "$heading"$'\n\n'"$inventory" || status=1
  inventory=''
  sent=1
}
if [[ $SIMULATION == failure ]]; then
  jq -e 'type == "array" and length > 0 and all(.[]; type == "string" and length == 40 and test("^[a-f0-9]{40}$"))' <<<"$REVISIONS" >/dev/null
  inventory=''
  sent=0
  while IFS= read -r sha; do
    source="$RUNNER_TEMP/results/payment-$sha-$GITHUB_RUN_ATTEMPT"
    if pending=$(node "$dir/assessment-inventory.mjs" "$source" "$sha"); then
      # The inventory already verified counts for all backends. Avoid
      # opening the full regression corpus for every passing neighbour.
      if compgen -G "$source/payment-failures-*.jsonl" >/dev/null &&
        ! PAYMENT_FUZZ_COMMIT="$sha" node "$dir/promote.mjs" "$source" "$sha"; then
        pending+=$'\n'"- $GITHUB_RUN_ID/$GITHUB_RUN_ATTEMPT/$sha/runner/missing candidate promotion rejected"
        status=1
      fi
    else
      pending+=$'\n'"- $sha incomplete evidence, promotion withheld"
      status=1
    fi
    if [[ -n $pending ]]; then
      inventory+="$pending"$'\n'
      if ((${#inventory} >= 48000)); then post_inventory; fi
    fi
  done < <(jq -r '.[]' <<<"$REVISIONS")
  if [[ -n $inventory || $sent == 0 ]]; then post_inventory; fi
fi

# A proposed fix normally precedes green replay. Only closing the observation
# requires a merged PR and a green replay on this exact main revision.
link_fix() {
  local details
  local -a args=()
  [[ $GITHUB_EVENT_NAME == workflow_dispatch && -z ${PAYMENT_FUZZ_SIGNIFICANT_WIP:-} &&
    $FAILURE =~ ^[a-f0-9]{64}$ && $FIX_PR =~ ^[1-9][0-9]*$ ]] || return 1
  details=$(gh pr view "$FIX_PR" --json number,baseRefName,state) || return 1
  jq -e --arg number "$FIX_PR" '.baseRefName=="main" and (.number|tostring)==$number' <<<"$details" >/dev/null || return 1
  if [[ $FIXED == true ]]; then
    [[ $SIMULATION == success && $(git rev-parse HEAD) == "$GITHUB_SHA" ]] || return 1
    jq -e '.state=="MERGED"' <<<"$details" >/dev/null || return 1
    args+=(--fixed)
  fi
  node "$dir/promote.mjs" --link "$FAILURE" "$FIX_PR" "${args[@]}" || return 1
  body="$body Link $FAILURE to #$FIX_PR."
}
if [[ -n ${FAILURE:-} || -n ${FIX_PR:-} || ${FIXED:-} == true ]]; then
  if ! link_fix; then
    echo "::error::Payment failure link or resolution refused"
    status=1
  fi
fi
if ! git diff --quiet -- "$corpus"; then
  git add -- "$corpus"
  git -c user.name='github-actions[bot]' -c user.email='41898282+github-actions[bot]@users.noreply.github.com' \
    commit -m "test(id): preserve payment failure evidence for run $GITHUB_RUN_ID" -- "$corpus"
  git push origin "HEAD:refs/heads/$branch"
  gh pr create --base main --head "$branch" --title "test(id): payment regression corpus for run $GITHUB_RUN_ID" --body "$body"
fi
exit "$status"
