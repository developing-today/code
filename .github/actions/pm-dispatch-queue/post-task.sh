#!/usr/bin/env bash
# post-task.sh — POST one repo-task packet to pm-dispatch /v1/tasks (#8950).
#
# Used by the pm-dispatch-queue composite action. Prints the response body on
# stdout and exits 0 on a 2xx; prints the failure to stderr and exits 1
# otherwise.
#
# A transient edge/origin failure (curl transport error, HTTP 000/429/502/503/
# 504/530 — 530 is Cloudflare's origin error; error 1033 is the
# dispatch.security.cab tunnel origin being unreachable, #25767/#25773)
# is retried with a fixed backoff when RETRYABLE=true. The caller sets
# RETRYABLE=true only when the payload carries a caller-supplied, invocation-
# stable dedupe_key. Without it, replaying a POST could enqueue a duplicate.
#
# Two failure classes are retried even when RETRYABLE=false, because in both
# the request provably never reached pm-dispatch's handler:
#   - HTTP 530 carrying Cloudflare's "error code: 1033" body, generated at the
#     edge when the tunnel to the origin is down (#25749), and
#   - HTTP 401 whose body says "token expired" while the job can mint a fresh
#     OIDC token (`ACTIONS_ID_TOKEN_REQUEST_URL`/`_TOKEN` present): the origin
#     rejected the bearer token before handling the request. A long
#     gateway outage outlives the token minted before the first attempt,
#     which is the failure post-session.sh fixed for /v1/sessions.
# A 530 or 401 without those signatures is retried only under the ordinary
# RETRYABLE rules, and a 401 brings a re-mint before the next attempt.
#
# Environment:
#   OIDC_TOKEN                 required  bearer token (audience pm-dispatch)
#   PAYLOAD                    required  JSON request body
#   RETRYABLE                  optional  "true" to retry transient failures (default false)
#   PM_DISPATCH_URL            optional  default https://dispatch.security.cab/v1/tasks
#   PM_DISPATCH_MAX_ATTEMPTS   optional  default 3 (only used when RETRYABLE=true)
#   PM_DISPATCH_RETRY_DELAY    optional  seconds between attempts, default 10
#   PM_DISPATCH_MAX_TIME       optional  per-attempt curl --max-time seconds, default 60
set -euo pipefail

url="${PM_DISPATCH_URL:-https://dispatch.security.cab/v1/tasks}"
: "${OIDC_TOKEN:?post-task: OIDC_TOKEN is required}"
: "${PAYLOAD:?post-task: PAYLOAD is required}"

# Fail closed on malformed env before any request (#23900): a
# whitespace-only/padded/newline-bearing token is not present, it is
# a forged Authorization header; a garbage payload or retry knob
# must not reach curl/sleep. Never echo the token value.
malformed() {
  echo "::error::pm-dispatch-queue: $1" >&2
  exit 2
}
if [[ ! $OIDC_TOKEN =~ ^[!-~]+$ ]]; then
  malformed "OIDC_TOKEN is malformed (contains whitespace/control characters)"
fi
if [[ ! $url =~ ^https://[^/[:space:][:cntrl:]] ]] || [[ ! $url =~ ^[!-~]+$ ]]; then
  malformed "PM_DISPATCH_URL must be a whitespace/control-free https:// URL"
fi
# The payload must be one JSON object with no duplicate keys at any
# level: jq (retry-safety checks below) is last-wins, so a duplicated
# dedupe_key could pass here while a first-wins server sees the
# empty first value and the retry stops being idempotent.
if ! printf '%s' "$PAYLOAD" | python3 -c '
import json, sys
# Explicit bounds (#23934): size, nesting depth, and node count are
# capped by name here, not left to parser recursion limits. The byte
# cap sits above the single-env-string exec limit, so no legitimate
# task packet (a flat repo/title/prompt/issue object) is affected;
# the depth/node caps are reachable within that limit and are what
# a hostile payload actually trips. The walk is iterative.
MAX_BYTES = 1048576
MAX_DEPTH = 100
MAX_NODES = 10000
raw = sys.stdin.buffer.read(MAX_BYTES + 1)
if len(raw) > MAX_BYTES:
    sys.exit(1)
# String-aware depth pre-scan, so over-deep nesting is refused by
# the named cap before the recursive JSON parser ever sees it.
depth = 0
in_string = False
escaped = False
for byte in raw:
    ch = chr(byte)
    if in_string:
        if escaped:
            escaped = False
        elif ch == "\\":
            escaped = True
        elif ch == chr(34):
            in_string = False
        continue
    if ch == chr(34):
        in_string = True
    elif ch in "{[":
        depth += 1
        if depth > MAX_DEPTH:
            sys.exit(1)
    elif ch in "}]":
        depth -= 1
def no_dupes(pairs):
    obj = {}
    for k, v in pairs:
        if k in obj:
            raise ValueError(f"duplicate key: {k}")
        obj[k] = v
    return obj
try:
    payload = json.loads(raw.decode("utf-8"), object_pairs_hook=no_dupes,
                         parse_constant=lambda c: (_ for _ in ()).throw(ValueError(c)))
except Exception:
    sys.exit(1)
if not isinstance(payload, dict):
    sys.exit(1)
nodes = 0
stack = [(payload, 1)]
while stack:
    value, depth = stack.pop()
    nodes += 1
    if nodes > MAX_NODES or depth > MAX_DEPTH:
        sys.exit(1)
    if isinstance(value, dict):
        stack.extend((v, depth + 1) for v in value.values())
    elif isinstance(value, list):
        stack.extend((v, depth + 1) for v in value)
sys.exit(0)
'; then
  malformed "PAYLOAD must be a JSON object with no duplicate keys, at most 1 MiB, nesting depth at most 100, at most 10000 nodes"
fi
case "${RETRYABLE:-false}" in
true | false) ;;
*) malformed "RETRYABLE must be exactly true or false" ;;
esac
if [[ ! ${PM_DISPATCH_MAX_ATTEMPTS:-3} =~ ^[0-9]+$ ]] ||
  [[ ${PM_DISPATCH_MAX_ATTEMPTS:-3} =~ ^0+$ ]]; then
  malformed "PM_DISPATCH_MAX_ATTEMPTS must be a positive integer"
fi
if [[ ! ${PM_DISPATCH_RETRY_DELAY:-10} =~ ^[0-9]+(\.[0-9]+)?$ ]]; then
  malformed "PM_DISPATCH_RETRY_DELAY must be a non-negative number"
fi
if [[ ! ${PM_DISPATCH_MAX_TIME:-60} =~ ^[0-9]+(\.[0-9]+)?$ ]] ||
  [[ ${PM_DISPATCH_MAX_TIME:-60} =~ ^0+(\.0+)?$ ]]; then
  malformed "PM_DISPATCH_MAX_TIME must be a positive number"
fi

max_attempts=1
if [ "${RETRYABLE:-false}" = "true" ]; then
  if ! printf '%s' "$PAYLOAD" | jq -e '(.dedupe_key | type == "string") and (.dedupe_key | length > 0)' >/dev/null; then
    echo "::error::pm-dispatch-queue: retries require a non-empty caller-supplied dedupe_key in the payload" >&2
    exit 1
  fi
  # Issue creation is NOT idempotent server-side: handleTasks creates the
  # tracking issue before it deduplicates the queue task, so replaying a
  # request whose response was lost would create a duplicate issue. Retries
  # are therefore restricted to requests that attach to an existing issue
  # (issue_number) or create no issue at all (issue != true).
  if ! printf '%s' "$PAYLOAD" | jq -e '(.issue != true) or (.issue_number | type == "number")' >/dev/null; then
    echo "::error::pm-dispatch-queue: retries require an existing issue_number or issue=false; issue creation is not idempotent" >&2
    exit 1
  fi
  max_attempts="${PM_DISPATCH_MAX_ATTEMPTS:-3}"
fi
delay="${PM_DISPATCH_RETRY_DELAY:-10}"
max_time="${PM_DISPATCH_MAX_TIME:-60}"

# Mint a fresh OIDC token before a retry that follows an auth rejection:
# a gateway outage can outlive the token minted before the first attempt.
# Bounded like the POST leg, and silent about the token value.
remint_oidc() {
  [[ -n ${ACTIONS_ID_TOKEN_REQUEST_URL:-} && -n ${ACTIONS_ID_TOKEN_REQUEST_TOKEN:-} ]] || return 1
  local fresh
  fresh="$(curl -fsS --connect-timeout 10 --max-time 30 \
    -H "Authorization: Bearer $ACTIONS_ID_TOKEN_REQUEST_TOKEN" \
    "${ACTIONS_ID_TOKEN_REQUEST_URL}&audience=pm-dispatch" | jq -r '.value // empty')" || return 1
  [[ -n $fresh ]] || return 1
  OIDC_TOKEN="$fresh"
}

attempt=1
while :; do
  curl_status=0
  response="$(curl -sS --connect-timeout 15 --max-time "$max_time" -w $'\n%{http_code}' -X POST "$url" \
    -H "Authorization: Bearer $OIDC_TOKEN" \
    -H "Content-Type: application/json" \
    -d "$PAYLOAD")" || curl_status=$?
  if [ "$curl_status" -eq 0 ]; then
    http_code="${response##*$'\n'}"
    body="${response%$'\n'*}"
  else
    http_code=000
    body="curl exited with status $curl_status"
  fi

  if [ "$http_code" -ge 200 ] && [ "$http_code" -lt 300 ]; then
    echo "$body"
    exit 0
  fi

  case "$http_code" in
  000 | 429 | 502 | 503 | 504 | 530) transient=true ;;
  401)
    # A 401 is transient only when the body names an expired OIDC token and
    # the job can mint a fresh one: a long gateway outage keeps retrying
    # past the token's lifetime, exactly the failure post-session.sh fixed
    # for /v1/sessions (runs 51634442508 / 51641388718 spent ~110s per
    # attempt and the last attempt died on "oidc: token expired").
    if [ -n "${ACTIONS_ID_TOKEN_REQUEST_URL:-}" ] &&
      [ -n "${ACTIONS_ID_TOKEN_REQUEST_TOKEN:-}" ] &&
      printf '%s' "$body" | grep -q "token expired"; then
      transient=true
    else
      transient=false
    fi
    ;;
  *) transient=false ;;
  esac

  # Edge-refused (#25749): a 530 whose body is Cloudflare's tunnel error
  # (error code: 1033) was answered by the edge, never by the origin, so
  # the retry cap for this failure is the configured attempt cap even
  # when RETRYABLE=false kept max_attempts at 1.
  retry_limit="$max_attempts"
  if [ "$http_code" = "530" ] && [ "$retry_limit" -lt "${PM_DISPATCH_MAX_ATTEMPTS:-3}" ] &&
    printf '%s' "$body" | grep -q "error code: 1033"; then
    retry_limit="${PM_DISPATCH_MAX_ATTEMPTS:-3}"
  fi
  # Auth-refused is the same class: the origin rejected the bearer token
  # before handling the request, so replaying it after a re-mint cannot
  # duplicate server-side state -- no dedupe key needed.
  if [ "$http_code" = "401" ] && [ "$transient" = "true" ] &&
    [ "$retry_limit" -lt "${PM_DISPATCH_MAX_ATTEMPTS:-3}" ]; then
    retry_limit="${PM_DISPATCH_MAX_ATTEMPTS:-3}"
  fi

  if [ "$transient" = "true" ] && [ "$attempt" -lt "$retry_limit" ]; then
    echo "::warning::pm-dispatch-queue: pm-dispatch POST /v1/tasks transient failure (HTTP $http_code, attempt $attempt/$retry_limit); retrying in ${delay}s" >&2
    echo "$body" >&2
    if [ "$http_code" = "401" ]; then
      if ! remint_oidc; then
        echo "::error::pm-dispatch-queue: could not mint a fresh OIDC token after an expired one; not retrying" >&2
        exit 1
      fi
    fi
    sleep "$delay"
    attempt=$((attempt + 1))
    continue
  fi

  echo "::error::pm-dispatch-queue: pm-dispatch POST /v1/tasks failed (HTTP $http_code, attempt $attempt/$retry_limit):" >&2
  echo "$body" >&2
  exit 1
done
