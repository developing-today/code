#!/usr/bin/env bash
# Focused oracle: mocked gh calls must label each generated issue and invoke
# GitHub's native addSubIssue mutation with that issue and epic #8979; targets
# outside developing-today/code and blank outputs must make no calls, and API
# failures must fail the script visibly.
set -euo pipefail

root="$(cd "$(dirname "$0")" && pwd)"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
cat >"$tmp/gh" <<'MOCK'
#!/usr/bin/env bash
set -euo pipefail
printf '%s\n' "$*" >>"$GH_CALLS"
if [[ "${FAIL_MUTATION:-0}" == 1 && "$*" == *addSubIssue* ]]; then
  echo '{"errors":[{"message":"denied"}]}'
  exit 1
fi
if [[ "$*" == *'query($owner:String!'* ]]; then
  child=""
  for arg in "$@"; do
    [[ "$arg" == child=* ]] && child="${arg#child=}"
  done
  printf '{"data":{"repository":{"parent":{"id":"PARENT_ID"},"child":{"id":"CHILD_%s"}}}}\n' "$child"
elif [[ "$*" == *addSubIssue* ]]; then
  child=""
  for arg in "$@"; do
    [[ "$arg" == issueId=* ]] && child="${arg#issueId=}"
  done
  number="${child#CHILD_}"
  printf '{"data":{"addSubIssue":{"issue":{"id":"%s","number":%s}}}}\n' "$child" "$number"
fi
MOCK
chmod +x "$tmp/gh"
export PATH="$tmp:$PATH"
export GH_TOKEN=test-token
export GH_CALLS="$tmp/calls"

bash "$root/attach-scheduled-issues-to-epic.sh" \
  --repo developing-today/code --bolt 101 --palette 202 --suggestions 303
for issue in 101 202 303; do
  grep -F "issue edit $issue --repo developing-today/code --add-label epic/scheduled-tasks" "$GH_CALLS" >/dev/null
  grep -F -- "-F child=$issue" "$GH_CALLS" >/dev/null
  grep -F -- "-F issueId=CHILD_$issue" "$GH_CALLS" >/dev/null
done
grep -F -- '-F parentIssueId=PARENT_ID' "$GH_CALLS" >/dev/null
[[ "$(grep -c addSubIssue "$GH_CALLS")" == 3 ]]

: >"$GH_CALLS"
bash "$root/attach-scheduled-issues-to-epic.sh" \
  --repo developing-today/code --bolt '' --palette 202 --suggestions ''
[[ "$(grep -c 'issue edit' "$GH_CALLS")" == 1 ]]

: >"$GH_CALLS"
bash "$root/attach-scheduled-issues-to-epic.sh" \
  --repo developing-today/zettel --bolt 101 --palette 202 --suggestions 303
test ! -s "$GH_CALLS"

if FAIL_MUTATION=1 bash "$root/attach-scheduled-issues-to-epic.sh" \
  --repo developing-today/code --bolt 101; then
  echo "expected native relationship failure to fail the script" >&2
  exit 1
fi

workflow="$root/../workflows/pm-scheduled.yml"
caller="$root/../workflows/agents.yml"
grep -F "steps.resolve.outputs.repo == 'developing-today/code'" "$workflow" >/dev/null
grep -F 'BOLT_ISSUE_NUMBER: ${{ steps.bolt.outputs.issue_number }}' "$workflow" >/dev/null
grep -F 'PALETTE_ISSUE_NUMBER: ${{ steps.palette.outputs.issue_number }}' "$workflow" >/dev/null
grep -F 'SUGGESTIONS_ISSUE_NUMBER: ${{ steps.suggestions.outputs.issue_number }}' "$workflow" >/dev/null
grep -F 'issues: write' "$caller" >/dev/null

echo "scheduled issue lineage test: passed (oracle: mocked label and addSubIssue calls plus workflow wiring)"
