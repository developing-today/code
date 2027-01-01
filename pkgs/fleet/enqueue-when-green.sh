#!/usr/bin/env bash
# Enqueue a PR once its declared required check succeeds.
# CLI: <PR> [--repo OWNER/REPO] [--check NAME] [--max-polls N] [--sleep SECONDS]
set -euo pipefail

usage() {
  local code="${1:-2}"
  cat >&2 <<USAGE
usage: ${0##*/} <PR> [--repo OWNER/REPO] [--check NAME] [--max-polls N] [--sleep SECONDS]
USAGE
  exit "$code"
}

PR=''
REPO='developing-today/code'
CHECK='basic: proxy port fallbacks'
MAX_POLLS=55
SLEEP_SECONDS=60

while (($# > 0)); do
  case "$1" in
  --help | -h)
    usage 0
    ;;
  --repo)
    (($# >= 2)) || usage
    REPO="$2"
    shift 2
    ;;
  --repo=*)
    REPO="${1#*=}"
    shift
    ;;
  --check)
    (($# >= 2)) || usage
    CHECK="$2"
    shift 2
    ;;
  --check=*)
    CHECK="${1#*=}"
    shift
    ;;
  --max-polls)
    (($# >= 2)) || usage
    MAX_POLLS="$2"
    shift 2
    ;;
  --max-polls=*)
    MAX_POLLS="${1#*=}"
    shift
    ;;
  --sleep)
    (($# >= 2)) || usage
    SLEEP_SECONDS="$2"
    shift 2
    ;;
  --sleep=*)
    SLEEP_SECONDS="${1#*=}"
    shift
    ;;
  --*)
    printf '%s: unknown option: %s\n' "${0##*/}" "$1" >&2
    usage
    ;;
  *)
    if [[ -n $PR ]]; then
      printf '%s: unexpected positional argument: %s\n' "${0##*/}" "$1" >&2
      usage
    fi
    PR="$1"
    shift
    ;;
  esac
done

[[ $PR =~ ^[0-9]+$ ]] || {
  printf '%s: PR must be a numeric id\n' "${0##*/}" >&2
  usage
}
[[ -n $REPO && -n $CHECK ]] || usage
[[ $MAX_POLLS =~ ^[0-9]+$ && $MAX_POLLS -ge 1 ]] || {
  printf '%s: --max-polls must be a positive integer\n' "${0##*/}" >&2
  usage
}
[[ $SLEEP_SECONDS =~ ^[0-9]+$ ]] || {
  printf '%s: --sleep must be a non-negative integer\n' "${0##*/}" >&2
  usage
}

for ((i = 1; i <= MAX_POLLS; i++)); do
  if ! CHECK_STATE="$(fleet pr view "$PR" --repo "$REPO" --json statusCheckRollup | jq -r --arg check "$CHECK" '
    ([.statusCheckRollup[]? | select(.name == $check)] | first) as $item
    | if $item == null then "MISSING" else "\($item.status)/\($item.conclusion // "")" end
  ')"; then
    printf '%s: failed to read check %q for PR %s in %s\n' "${0##*/}" "$CHECK" "$PR" "$REPO" >&2
    exit 1
  fi

  printf 'poll %s/%s: pr=%s check=%q state=%s\n' "$i" "$MAX_POLLS" "$PR" "$CHECK" "$CHECK_STATE"
  if [[ $CHECK_STATE == 'COMPLETED/SUCCESS' ]]; then
    if ! PR_NODE_ID="$(fleet pr view "$PR" --repo "$REPO" --json id --jq .id)"; then
      printf '%s: failed to read PR node id for %s in %s\n' "${0##*/}" "$PR" "$REPO" >&2
      exit 1
    fi
    if ! ENQUEUE_RESULT="$(fleet gh api graphql \
      -f query='mutation($id: ID!) { enqueuePullRequest(input: {pullRequestId: $id}) { mergeQueueEntry { position } } }' \
      -f id="$PR_NODE_ID")"; then
      printf '%s: failed to enqueue PR %s in %s\n' "${0##*/}" "$PR" "$REPO" >&2
      exit 1
    fi
    if ! jq -e '.data.enqueuePullRequest.mergeQueueEntry.position != null' >/dev/null <<<"$ENQUEUE_RESULT"; then
      printf '%s: enqueue response did not contain a merge queue position\n' "${0##*/}" >&2
      printf '%s\n' "$ENQUEUE_RESULT" >&2
      exit 1
    fi
    printf '%s\n' "${ENQUEUE_RESULT:0:300}"
    exit 0
  fi
  case "$CHECK_STATE" in
  COMPLETED/FAILURE | COMPLETED/CANCELLED)
    printf 'BASIC CHECK NOT GREEN: %s\n' "$CHECK_STATE" >&2
    exit 1
    ;;
  esac
  if ((i < MAX_POLLS)); then
    sleep "$SLEEP_SECONDS"
  fi
done

printf 'TIMEOUT waiting for check %q on PR %s in %s after %s polls\n' "$CHECK" "$PR" "$REPO" "$MAX_POLLS" >&2
exit 1
