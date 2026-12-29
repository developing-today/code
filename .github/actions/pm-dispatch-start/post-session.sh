#!/usr/bin/env bash
# Contract: no command-line arguments. Requires OIDC_TOKEN, PAYLOAD, and
# IDEMPOTENCY_KEY; returns the response body followed by its HTTP status.
set -euo pipefail

if (($# != 0)); then
  echo "usage: post-session.sh (no arguments)" >&2
  exit 2
fi
for name in OIDC_TOKEN PAYLOAD IDEMPOTENCY_KEY; do
  if [[ -z ${!name:-} ]]; then
    echo "pm-dispatch-start: $name must be set" >&2
    exit 1
  fi
done
if [[ ! $IDEMPOTENCY_KEY =~ ^[A-Za-z0-9._~-]{1,255}$ ]]; then
  echo "pm-dispatch-start: IDEMPOTENCY_KEY must be 1..255 safe header characters" >&2
  exit 1
fi

# POST /v1/sessions with bounded retries on transient gateway failures.
# HTTP 530 is Cloudflare's origin-error status: error 1033 means the
# dispatch.security.cab tunnel origin was unreachable, the same transient
# edge failure class as 502/503/504 (runs 49380865250 / 49404489603 failed
# whole scheduled workflows on a single 530 with no retry; #25767/#25773).
# The idempotency key is created by the action once and is constant here.
# Slow gateway failures outlive the OIDC token minted before the first
# attempt: runs 51634442508 / 51641388718 spent ~110s per 502 attempt and
# the final attempt failed 401 "oidc: token expired" instead of reaching
# the service. Re-mint before every retry when the job's token-request
# env is present (the calling job grants id-token: write), and treat a
# 401 token-expired response as retryable on the same terms.
remint_oidc() {
  [[ -n ${ACTIONS_ID_TOKEN_REQUEST_URL:-} && -n ${ACTIONS_ID_TOKEN_REQUEST_TOKEN:-} ]] || return 1
  local fresh
  # Bound the re-mint like the POST leg (#28781): an unbounded curl
  # here can hold the step past the job timeout on a slow token
  # endpoint, defeating the per-attempt bound below.
  fresh="$(curl -fsS --connect-timeout 10 --max-time 30 -H "Authorization: Bearer $ACTIONS_ID_TOKEN_REQUEST_TOKEN" \
    "${ACTIONS_ID_TOKEN_REQUEST_URL}&audience=pm-dispatch" | jq -r '.value // empty')" || return 1
  [[ -n $fresh ]] || return 1
  OIDC_TOKEN="$fresh"
}

http_code=""
body=""
attempt=1
max_attempts=4
while :; do
  if [ "$attempt" -gt 1 ]; then
    remint_oidc || true
  fi
  curl_rc=0
  # Bound each attempt (#28781): an unbounded curl let one slow 502
  # hold the step ~110s, so four attempts burned ~8 minutes and the
  # OIDC token expired mid-retry. 60s is ample for a session create;
  # a timeout is a transport error (000) and retries on the same terms.
  response="$(curl -sS --connect-timeout 10 --max-time 60 -w $'\n%{http_code}' -X POST "https://dispatch.security.cab/v1/sessions" \
    -H "Authorization: Bearer $OIDC_TOKEN" \
    -H "Content-Type: application/json" \
    -H "Idempotency-Key: $IDEMPOTENCY_KEY" \
    -d "$PAYLOAD")" || curl_rc=$?
  if [ "$curl_rc" -ne 0 ]; then
    http_code="000"
    body="curl transport error (exit $curl_rc)"
  else
    http_code="${response##*$'\n'}"
    body="${response%$'\n'*}"
  fi
  if [ "$http_code" -ge 200 ] && [ "$http_code" -lt 300 ]; then
    break
  fi
  case "$http_code" in
  000 | 429 | 502 | 503 | 504 | 530) ;;
  401)
    [[ $body == *"token expired"* && -n ${ACTIONS_ID_TOKEN_REQUEST_URL:-} && -n ${ACTIONS_ID_TOKEN_REQUEST_TOKEN:-} ]] || break
    ;;
  *) break ;;
  esac
  if [ "$attempt" -ge "$max_attempts" ]; then
    break
  fi
  delay=5
  if [ "$attempt" -eq 2 ]; then delay=15; fi
  if [ "$attempt" -ge 3 ]; then delay=30; fi
  echo "::warning::pm-dispatch-start: pm-dispatch POST /v1/sessions attempt $attempt/$max_attempts failed (HTTP $http_code); retrying in ${delay}s" >&2
  sleep "$delay"
  attempt=$((attempt + 1))
done

printf '%s\n%s' "$body" "$http_code"
