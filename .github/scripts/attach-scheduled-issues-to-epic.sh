#!/usr/bin/env bash
# Attach newly created Scheduled Bolt/Palette/Suggestions issues to the
# scheduled-tasks epic. Command-line contract: --repo REPO and any subset
# of --bolt ISSUE, --palette ISSUE, --suggestions ISSUE. Parse all arguments
# before any subprocess or network call; issue values are positive integers
# or empty (skipped). Requires GH_TOKEN and the caller's issues:write grant.
set -euo pipefail

usage() {
  printf 'usage: %q --repo REPO [--bolt ISSUE] [--palette ISSUE] [--suggestions ISSUE]\n' "$0" >&2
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
# Owner shape is GitHub's: alphanumerics/hyphens only (no underscore
# or dot), no leading/trailing hyphen, at most 39 characters. The
# looser class accepted ../.., ./., foo_bar/baz, foo.bar/baz and
# foo-/baz into the foreign-repo skip, exit 0 (#24022).
[[ $repo =~ ^[A-Za-z0-9]([A-Za-z0-9-]{0,37}[A-Za-z0-9])?/[A-Za-z0-9_.-]+$ ]] || usage
repo_name="${repo#*/}"
# A dot-only or .git-suffixed name is not a GitHub repository name.
[[ ! $repo_name =~ ^\.+$ && ${repo_name,,} != *.git ]] || usage
((${#repo_name} <= 100)) || usage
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
  printf 'pm-scheduled: target %q is not developing-today/code; issue lineage skipped\n' "$repo"
  exit 0
fi
repo="developing-today/code"
[[ -n ${GH_TOKEN:-} ]] || {
  echo "::error::GH_TOKEN is required for scheduled issue lineage" >&2
  exit 1
}
# A whitespace-only or padded token is malformed, not present
# (#23861): it would exit 0 with nothing to attach, or fail later
# inside gh with an opaque auth error. Never echo the value. The
# printable-ASCII shape (release-gate.sh, #23932) also rejects
# NBSP/BOM/ZWSP padding, which [[:space:][:cntrl:]] let through to
# the GraphQL call (#24049).
if [[ ! $GH_TOKEN =~ ^[!-~]+$ ]]; then
  echo "::error::GH_TOKEN is malformed (contains whitespace/control characters)" >&2
  exit 1
fi

# Attach one issue. Returns non-zero on any failure; the caller
# attempts every requested issue so one failure cannot abandon the
# rest (#24022). Called in a || context, so set -e is suppressed in
# here: every fallible step returns explicitly.
attach_issue() {
  local issue="$1" ids parent_id child_id child_parent_id child_parent_number linked
  ids="$(gh api graphql \
    -f query='query($owner:String!,$name:String!,$parent:Int!,$child:Int!){repository(owner:$owner,name:$name){parent:issue(number:$parent){id number} child:issue(number:$child){id number parent{id number}}}}' \
    -F owner=developing-today \
    -F name=code \
    -F parent=8979 \
    -F child="$issue")" || return 1
  # Verify identity shape before trusting it (#24022): ids are
  # non-empty strings, the parent really is #8979, the child really
  # is the requested issue, and an existing parent, when present, is
  # an object with a string id and numeric number. A numeric id or a
  # string parent previously reached the mutation or died as a raw
  # jq error.
  if ! jq -e --argjson child "$issue" '
    (.data.repository.parent
      | type == "object" and (.id | type == "string" and length > 0)
        and .number == 8979)
    and (.data.repository.child
      | type == "object" and (.id | type == "string" and length > 0)
        and .number == $child)
    and (.data.repository.child.parent == null
      or (.data.repository.child.parent
        | type == "object" and (.id | type == "string" and length > 0)
          and (.number | type == "number")))
  ' <<<"$ids" >/dev/null 2>&1; then
    echo "::error::could not resolve epic and child issue IDs for #$issue" >&2
    return 1
  fi
  parent_id="$(jq -r '.data.repository.parent.id' <<<"$ids")" || return 1
  child_id="$(jq -r '.data.repository.child.id' <<<"$ids")" || return 1
  child_parent_id="$(jq -r '.data.repository.child.parent.id // empty' <<<"$ids")" || return 1
  child_parent_number="$(jq -r '.data.repository.child.parent.number // empty' <<<"$ids")" || return 1
  if [[ -n $child_parent_id ]]; then
    if [[ $child_parent_id == "$parent_id" && $child_parent_number == 8979 ]]; then
      echo "Issue #$issue is already a sub-issue of #8979"
    elif [[ $child_parent_id == "$parent_id" ]]; then
      echo "::error::issue #$issue parent id matches #8979 but its number is $child_parent_number; refusing" >&2
      return 1
    else
      echo "::error::issue #$issue already has a different native parent; refusing to replace it" >&2
      return 1
    fi
  else
    linked="$(gh api graphql \
      -f query='mutation($issueId:ID!,$subIssueId:ID!){addSubIssue(input:{issueId:$issueId,subIssueId:$subIssueId}){subIssue{id number}}}' \
      -F issueId="$parent_id" \
      -F subIssueId="$child_id")" || return 1
    if ! jq -e --arg id "$child_id" --argjson number "$issue" '
      (.data.addSubIssue.subIssue
        | type == "object" and .id == $id and .number == $number)
    ' <<<"$linked" >/dev/null 2>&1; then
      echo "::error::native sub-issue relationship was not confirmed for #$issue under #8979" >&2
      return 1
    fi
    echo "Attached #$issue to #8979"
  fi
  gh issue edit "$issue" --repo "$repo" --add-label epic/scheduled-tasks || return 1
  echo "Applied epic/scheduled-tasks to #$issue"
}

failures=0
for issue in "$bolt" "$palette" "$suggestions"; do
  [[ -n $issue ]] || continue
  attach_issue "$issue" || failures=$((failures + 1))
done
if ((failures > 0)); then
  echo "::error::$failures scheduled issue(s) could not be attached to #8979" >&2
  exit 1
fi
