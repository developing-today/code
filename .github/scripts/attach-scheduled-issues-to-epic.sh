#!/usr/bin/env bash
# Attach newly created Scheduled Bolt/Palette/Suggestions issues to the
# scheduled-tasks epic. Command-line contract: --repo REPO and any subset
# of --bolt ISSUE, --palette ISSUE, --suggestions ISSUE. Parse all arguments
# before any subprocess or network call; issue values are positive integers
# or empty (skipped). Requires GH_TOKEN and the caller's issues:write grant.
set -euo pipefail

usage() {
  echo "usage: $0 --repo REPO [--bolt ISSUE] [--palette ISSUE] [--suggestions ISSUE]" >&2
  exit 2
}

repo=""
bolt=""
palette=""
suggestions=""
declare -A seen=()
while (($#)); do
  (($# >= 2)) || usage
  key="$1"
  value="$2"
  shift 2
  case "$key" in
    --repo|--bolt|--palette|--suggestions) ;;
    *) usage ;;
  esac
  [[ -z "${seen[$key]+set}" ]] || usage
  seen[$key]=1
  case "$key" in
    --repo) repo="$value" ;;
    --bolt) bolt="$value" ;;
    --palette) palette="$value" ;;
    --suggestions) suggestions="$value" ;;
  esac
done
[[ -n "$repo" ]] || usage
for issue in "$bolt" "$palette" "$suggestions"; do
  [[ -z "$issue" || "$issue" =~ ^[1-9][0-9]*$ ]] || usage
done

if [[ "$repo" != "developing-today/code" ]]; then
  echo "pm-scheduled: target $repo is not developing-today/code; issue lineage skipped"
  exit 0
fi
[[ -n "${GH_TOKEN:-}" ]] || { echo "::error::GH_TOKEN is required for scheduled issue lineage" >&2; exit 1; }

for issue in "$bolt" "$palette" "$suggestions"; do
  [[ -n "$issue" ]] || continue

  gh issue edit "$issue" --repo "$repo" --add-label epic/scheduled-tasks

  ids="$(gh api graphql \
    -f query='query($owner:String!,$name:String!,$parent:Int!,$child:Int!){repository(owner:$owner,name:$name){parent:issue(number:$parent){id} child:issue(number:$child){id}}}' \
    -F owner=developing-today \
    -F name=code \
    -F parent=8979 \
    -F child="$issue")"
  parent_id="$(jq -er '.data.repository.parent.id // empty' <<<"$ids")"
  child_id="$(jq -er '.data.repository.child.id // empty' <<<"$ids")"
  [[ -n "$parent_id" && -n "$child_id" ]] || { echo "::error::could not resolve epic and child issue IDs for #$issue" >&2; exit 1; }

  linked="$(gh api graphql \
    -f query='mutation($issueId:ID!,$parentIssueId:ID!){addSubIssue(input:{issueId:$issueId,parentIssueId:$parentIssueId}){issue{id number}}}' \
    -F issueId="$child_id" \
    -F parentIssueId="$parent_id")"
  jq -e --arg id "$child_id" --argjson number "$issue" \
    '.data.addSubIssue.issue.id == $id and .data.addSubIssue.issue.number == $number' \
    <<<"$linked" >/dev/null || {
    echo "::error::native sub-issue relationship was not confirmed for #$issue under #8979" >&2
    exit 1
  }
  echo "Attached #$issue to #8979 with epic/scheduled-tasks"
done
