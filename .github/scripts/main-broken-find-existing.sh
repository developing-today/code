#!/usr/bin/env bash
# main-broken-find-existing (#9546): find the main-broken issue that
# already tracks a failing main run, searching OPEN AND CLOSED issues.
#
# Why this exists: the watcher used to search OPEN issues by
# Breakage-ID only, through the GitHub search index. The index lags a
# just-filed issue, and a run whose issue had already closed was
# invisible, so one failing run (43392267205) was filed three times
# (#9523, #9528, #9531) and each filing spawned its own fix session.
# This helper lists main-broken issues and matches their bodies
# locally, which does not depend on search-index freshness.
#
# Match priority (first match wins):
#   0. OPEN issue whose body carries this Breakage-ID (recurrence of
#      an open breakage: append, the chain's long-standing rule)
#   1. OPEN issue whose body carries this run's URL (same run,
#      already filed: append)
#   2. CLOSED issue whose body carries this run's URL (same run,
#      already filed and closed: comment there, file nothing)
# A CLOSED issue is never matched by Breakage-ID alone: a new run with
# the same failing jobs is a genuine recurrence and must file fresh.
#
# Env in:  GH_REPO, BID (Breakage-ID), RUN_ID
# Stdout:  "<number>\t<state>" (state lower-case) or nothing.
set -euo pipefail
# Argument contract (#3352, #23737): no positional arguments;
# RUN_ID is all digits and BID is one whole token. Matching below
# is token-bounded, never raw substring: a prefix RUN_ID or a
# substring BID must not match another run's issue and suppress
# filing for the new run.
if [ "$#" -ne 0 ]; then
  echo "usage: main-broken-find-existing.sh (no arguments; env: GH_REPO, BID, RUN_ID)" >&2
  echo "main-broken-find-existing: usage error: unexpected argument(s): $*" >&2
  exit 2
fi
: "${GH_REPO:?GH_REPO required}" "${BID:?BID required}" "${RUN_ID:?RUN_ID required}"
case "$RUN_ID" in
*[!0-9]*)
  echo "main-broken-find-existing: usage error: RUN_ID must be all digits, got: $RUN_ID" >&2
  exit 2
  ;;
esac
# Canonicalize RUN_ID (#23987): a zero-padded id ("043392267205", e.g.
# a hand-typed workflow_dispatch input) passes the digits check but
# its /actions/runs/<id> needle never appears in a body carrying the
# canonical URL, so the helper would certify "no existing issue" and
# the watcher would file a duplicate. Strip leading zeros; an
# all-zero or absurdly long id is a usage error, never a needle.
RUN_ID="${RUN_ID#"${RUN_ID%%[!0]*}"}"
if [ -z "$RUN_ID" ] || [ "${#RUN_ID}" -gt 20 ]; then
  echo "main-broken-find-existing: usage error: RUN_ID must be a positive run id of at most 20 digits" >&2
  exit 2
fi
# BID is minted as 12 hex chars; bound it so an unbounded token
# cannot become an unbounded regex needle (#23987).
if [ "${#BID}" -gt 128 ]; then
  echo "main-broken-find-existing: usage error: BID is too long (${#BID} chars, max 128)" >&2
  exit 2
fi
case "$BID" in
*[!A-Za-z0-9_-]*)
  echo "main-broken-find-existing: usage error: BID must be a single token, got: $BID" >&2
  exit 2
  ;;
esac
case "$GH_REPO" in
*[!A-Za-z0-9_./-]* | /* | */ | *//* | *.*/* | */.*)
  echo "main-broken-find-existing: usage error: GH_REPO must be owner/name, got: $GH_REPO" >&2
  exit 2
  ;;
*/*/*)
  echo "main-broken-find-existing: usage error: GH_REPO must be owner/name, got: $GH_REPO" >&2
  exit 2
  ;;
*/*) ;;
*)
  echo "main-broken-find-existing: usage error: GH_REPO must be owner/name, got: $GH_REPO" >&2
  exit 2
  ;;
esac

# shellcheck source=main-broken-gh-read.sh
source "${BASH_SOURCE[0]%/*}/main-broken-gh-read.sh"
issues_pages=$(main_broken_gh_read api --paginate --slurp \
  "repos/$GH_REPO/issues?state=all&labels=main-broken&per_page=100")
# `gh issue list --limit 200` silently caps the candidate set. A full
# first page cannot prove that no matching issue exists later, so read
# every API page before applying the match priority. The issues endpoint
# also returns pull requests; those are not breakage trackers and must
# not be considered.
if ! issues=$(printf '%s' "$issues_pages" | jq -ce '
  if type != "array" then error("pages must be an array") else . end
  | if all(.[]; type == "array") then [ .[][] ] else error("page must be an array") end
  | map(select(has("pull_request") | not))
'); then
  echo "main-broken-find-existing: paginated issue list is misshapen; refusing to certify no existing issue" >&2
  exit 2
fi
# A misshapen list must never read as "no existing issue" (#23828):
# an entry whose state is not open/closed (the REST API's lowercase
# spelling) would silently never match, and the watcher would file a
# duplicate. Likewise a float/negative .number would print a non-issue
# append target, duplicate numbers make the match ambiguous, and
# body:false is not an empty body (#23987).
if ! printf '%s' "$issues" | jq -e \
  'type == "array"
     and (([.[].number] | unique | length) == length)
     and all(.[]; type == "object"
     and (.number | type == "number" and . == floor and . > 0
          and . <= 9007199254740991)
     and (.state == "open" or .state == "closed")
     and (.body == null or (.body | type == "string")))' >/dev/null; then
  echo "main-broken-find-existing: issue list is misshapen; refusing to certify no existing issue" >&2
  exit 2
fi
printf '%s' "$issues" | jq -r --arg bid "$BID" --arg run "/actions/runs/$RUN_ID" '
  # Whole-token match: the needle must not be flanked by a token
  # character (for the run URL, a following digit would make it a
  # longer run id; the BID likewise must not be part of a longer
  # token). Regex metacharacters in the needle are escaped first.
  def esc: gsub("(?<c>[\\.\\+\\*\\?\\(\\)\\|\\[\\]\\{\\}\\$\\^])"; "\\\(.c)");
  def token_contains($needle):
    test("(^|[^A-Za-z0-9_-])" + ($needle | esc) + "($|[^A-Za-z0-9_-])");
  # The run needle already starts with "/actions/runs/", so only
  # the trailing boundary matters: a following digit would make
  # this a longer run id than the one being looked up.
  def run_contains($needle):
    test(($needle | esc) + "($|[^0-9])");
  def rank:
    if .state == "open" and ((.body // "") | token_contains($bid)) then 0
    elif .state == "open" and ((.body // "") | run_contains($run)) then 1
    elif .state == "closed" and ((.body // "") | run_contains($run)) then 2
    else empty end;
  # Equal ranks tie-break by smallest issue number (earliest filed),
  # never by gh list order (#23987).
  [ .[] | {number, state, r: rank} ]
  | sort_by([.r, .number]) | .[0] // empty
  | "\(.number)\t\(.state)"'
