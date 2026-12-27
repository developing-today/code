#!/usr/bin/env bash
# Main's trusted checkout imports inert, validated JSON only. Never run WIP
# code in this job, or stage anything except the corpus in the new worktree.
set -euo pipefail
[[ $GITHUB_REPOSITORY == developing-today/code && $GITHUB_REF == refs/heads/main ]]
[[ $GITHUB_RUN_ID =~ ^[0-9]+$ && $GITHUB_RUN_ATTEMPT =~ ^[0-9]+$ ]]
run="$GITHUB_RUN_ID/attempts/$GITHUB_RUN_ATTEMPT"
url="https://github.com/developing-today/code/actions/runs/$run"
branch="graph/32587-corpus-$GITHUB_RUN_ID-$GITHUB_RUN_ATTEMPT"
tree="$RUNNER_TEMP/corpus-pr"
git worktree add -b "$branch" "$tree" HEAD
cd "$tree"
dir=pkgs/id-explorer/test/payment-fuzz
corpus="$dir/corpus.jsonl"
body="Recorded by $url. Refs #32587. Inspect the original measurements and replay before merging."
if [[ $SIMULATION == failure ]]; then
  gh issue comment 32587 --body "Assessment pending for $url. Inspect each failed revision and backend, including any missing reports. Record the cause, evidence and remedy with the run and attempt. No retry or automatic reclassification."
  jq -e 'type == "array" and length > 0 and all(.[]; test("^[a-f0-9]{40}$"))' <<< "$REVISIONS" >/dev/null
  missing=0
  while IFS= read -r sha; do
    source="$RUNNER_TEMP/results/payment-$sha-$GITHUB_RUN_ATTEMPT"
    if [[ ! -d $source || -L $source ]]; then
      echo "::error::Missing report directory for $sha"
      missing=1
      continue
    fi
    if [[ $GITHUB_EVENT_NAME == push || -n ${PAYMENT_FUZZ_SIGNIFICANT_WIP:-} ]]; then
      PAYMENT_FUZZ_COMMIT="$sha" node "$dir/promote.mjs" "$source" "$sha"
    fi
  done < <(jq -r '.[]' <<< "$REVISIONS")
elif [[ $SIMULATION == success && $GITHUB_EVENT_NAME == workflow_dispatch ]]; then
  [[ $FAILURE =~ ^[a-f0-9]{64}$ && $FIX_PR =~ ^[1-9][0-9]*$ && -z ${PAYMENT_FUZZ_SIGNIFICANT_WIP:-} ]]
  details=$(gh pr view "$FIX_PR" --json number,baseRefName,state)
  jq -e --arg number "$FIX_PR" '.baseRefName=="main" and (.number|tostring)==$number' <<< "$details" >/dev/null
  args=()
  if [[ $FIXED == true ]]; then
    jq -e '.state=="MERGED"' <<< "$details" >/dev/null
    [[ $(git rev-parse HEAD) == "$GITHUB_SHA" ]]
    args+=(--fixed)
  fi
  node "$dir/promote.mjs" --link "$FAILURE" "$FIX_PR" "${args[@]}"
  body="$body Link $FAILURE to #$FIX_PR."
else
  exit 1
fi
if ! git diff --quiet -- "$corpus"; then
  git add -- "$corpus"
  git -c user.name='github-actions[bot]' -c user.email='41898282+github-actions[bot]@users.noreply.github.com' \
    commit -m "test(id): preserve payment failure evidence for run $GITHUB_RUN_ID" -- "$corpus"
  git push origin "HEAD:refs/heads/$branch"
  gh pr create --base main --head "$branch" --title "test(id): payment regression corpus for run $GITHUB_RUN_ID" --body "$body"
fi
exit "${missing:-0}"
