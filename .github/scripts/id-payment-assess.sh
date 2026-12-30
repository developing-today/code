#!/usr/bin/env bash
# Assessment is always an explicit human decision. It never changes the
# measured workflow result, the corpus, or the timing limits.
set -euo pipefail
[[ $GITHUB_REPOSITORY == developing-today/code && $GITHUB_REF == refs/heads/main ]]
[[ $GITHUB_EVENT_NAME == workflow_dispatch && ${OTHER_ACTION:-false} == false ]]
format='^([1-9][0-9]*)/([1-9][0-9]*)/([0-9a-f]{40})/(model|ledger|integrated|runner)/([a-z][a-z0-9-]{0,63})$'
[[ $OCCURRENCE =~ $format ]]
run=${BASH_REMATCH[1]}
attempt=${BASH_REMATCH[2]}
sha=${BASH_REMATCH[3]}
backend=${BASH_REMATCH[4]}
[[ $EVIDENCE =~ [[:alnum:]] && ${#EVIDENCE} -le 4000 ]]
case "$CLASSIFICATION" in
true-regression | budget-too-tight | ci-unreliability | worker-noise) ;;
*) exit 1 ;;
esac
endpoint="repos/$GITHUB_REPOSITORY/actions/runs/$run/attempts/$attempt"
gh api "$endpoint" | jq -e '
  .path == ".github/workflows/id-payment-fuzz.yml" and .conclusion == "failure"
' >/dev/null
# Old attempts and singleton jobs name the revision directly. In a group,
# require a failed step for this SHA, never the failure of its neighbour.
job=$(gh api --paginate "$endpoint/jobs?per_page=100" |
  jq -ser --arg sha "$sha" --arg backend "$backend" '
    def failed: .conclusion == "failure" or .conclusion == "timed_out";
    ("simulate ("+$sha+")") as $name |
    [.[].jobs[] | select(failed) |
      select(.name == $name or
        ((.name | test("^simulate group [1-9][0-9]{0,2}$")) and
         any(.steps[]?; .name == $name and
           (failed or ($backend == "runner" and (.conclusion == "skipped" or .conclusion == "cancelled")))))) |
      .id] | if length == 1 then .[0] else error("no unique failed payment job") end')
[[ $job =~ ^[1-9][0-9]*$ ]]
target="https://github.com/$GITHUB_REPOSITORY/actions/runs/$run/job/$job"
body="$RUNNER_TEMP/payment-assessment.md"
{
  printf 'Payment assessment for [%s](%s), recorded by %s.\n\n' "$OCCURRENCE" "$target" "$GITHUB_ACTOR"
  printf '**%s**\n\n' "$CLASSIFICATION"
  printf '%s\n' "$EVIDENCE" | sed 's/^/    /'
} >"$body"
gh issue comment 32587 --body-file "$body"
cat "$body" >>"$GITHUB_STEP_SUMMARY"
