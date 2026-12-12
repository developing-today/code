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
  --repo | --bolt | --palette | --suggestions) ;;
  *) usage ;;
  esac
  [[ -z ${seen[$key]+set} ]] || usage
  seen[$key]=1
  # An option-like value means the flag's value is missing (#23754):
  # consuming it would turn a malformed invocation into the deliberate
  # foreign-repo skip (exit 0, lineage silently lost).
  [[ $value != -* ]] || usage
  case "$key" in
  --repo) repo="$value" ;;
  --bolt) bolt="$value" ;;
  --palette) palette="$value" ;;
  --suggestions) suggestions="$value" ;;
  esac
done
[[ -n $repo ]] || usage
# A misshapen repo (padded, control-bearing, not owner/name) is a
# usage error, never the deliberate foreign-repo skip (#23839):
# consuming it would silently lose issue lineage, the #23754 shape.
[[ $repo =~ ^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$ ]] || usage
for issue in "$bolt" "$palette" "$suggestions"; do
  [[ -z $issue || $issue =~ ^[1-9][0-9]{0,9}$ ]] || usage
  if [[ -n $issue ]] && ((issue > 2147483647)); then
    usage
  fi
done
# The same issue number for two task flags would attach/label it
# twice and mask a wiring mix-up (#23839).
for pair in "$bolt $palette" "$bolt $suggestions" "$palette $suggestions"; do
  read -r first second <<<"$pair"
  if [[ -n ${first:-} && $first == "${second:-}" ]]; then
    usage
  fi
done

# GitHub owner/name matching is case-insensitive: a case variant of
# the canonical repo is this repo, not a foreign skip (#23839).
if [[ ${repo,,} != "developing-today/code" ]]; then
  echo "pm-scheduled: target $repo is not developing-today/code; issue lineage skipped"
  exit 0
fi
repo="developing-today/code"
[[ -n ${GH_TOKEN:-} ]] || {
  echo "::error::GH_TOKEN is required for scheduled issue lineage" >&2
  exit 1
}
# A whitespace-only or padded token is malformed, not present
# (#23861): it would exit 0 with nothing to attach, or fail later
# inside gh with an opaque auth error. Never echo the value.
if [[ $GH_TOKEN =~ [[:space:][:cntrl:]] ]]; then
  echo "::error::GH_TOKEN is malformed (contains whitespace/control characters)" >&2
  exit 1
fi

for issue in "$bolt" "$palette" "$suggestions"; do
  [[ -n $issue ]] || continue

  ids="$(gh api graphql \
    -f query='query($owner:String!,$name:String!,$parent:Int!,$child:Int!){repository(owner:$owner,name:$name){parent:issue(number:$parent){id} child:issue(number:$child){id parent{id number}}}}' \
    -F owner=developing-today \
    -F name=code \
    -F parent=8979 \
    -F child="$issue")"
  parent_id="$(jq -er '.data.repository.parent.id // empty' <<<"$ids")"
  child_id="$(jq -er '.data.repository.child.id // empty' <<<"$ids")"
  child_parent_id="$(jq -r '.data.repository.child.parent.id // empty' <<<"$ids")"
  [[ -n $parent_id && -n $child_id ]] || {
    echo "::error::could not resolve epic and child issue IDs for #$issue" >&2
    exit 1
  }
  if [[ -n $child_parent_id ]]; then
    if [[ $child_parent_id == "$parent_id" ]]; then
      echo "Issue #$issue is already a sub-issue of #8979"
    else
      echo "::error::issue #$issue already has a different native parent; refusing to replace it" >&2
      exit 1
    fi
  else
    linked="$(gh api graphql \
      -f query='mutation($issueId:ID!,$subIssueId:ID!){addSubIssue(input:{issueId:$issueId,subIssueId:$subIssueId}){subIssue{id number}}}' \
      -F issueId="$parent_id" \
      -F subIssueId="$child_id")"
    jq -e --arg id "$child_id" --argjson number "$issue" \
      '.data.addSubIssue.subIssue.id == $id and .data.addSubIssue.subIssue.number == $number' \
      <<<"$linked" >/dev/null || {
      echo "::error::native sub-issue relationship was not confirmed for #$issue under #8979" >&2
      exit 1
    }
    echo "Attached #$issue to #8979"
  fi
  gh issue edit "$issue" --repo "$repo" --add-label epic/scheduled-tasks
  echo "Applied epic/scheduled-tasks to #$issue"
done
