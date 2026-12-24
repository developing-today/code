#!/usr/bin/env bash
# C2 event-drain detector (#9570 design D4 step 3; slice C2-S2 #17077).
#
# Polls the fleet-queue store's `drain-due:*` watermark keys — the
# signals the github-ci Worker raises when a per-kind queue crosses
# its threshold — and wakes Muse naming the due kinds. The wake's
# prompt (~/hooks/definitions/event-drain.json) runs the drain
# runner (scripts/fleet/event-drain/drain_events.py) for those
# kinds. The runner clears a signal only after advancing its
# cursor, so a kind that stays due across polls is re-woken until
# it drains. Wake immediately on a changed set. Re-wake an unchanged
# set after 15 minutes so a failed drain cannot silence its own retry.
#
# Store access: TURSO_QUEUE_URL plus a token read from
# $EVENT_DRAIN_TOKEN_FILE (default ~/.config/queue-broker/token is
# NOT assumed — set EVENT_DRAIN_TOKEN_FILE or TURSO_QUEUE_TOKEN in
# the environment the hook runtime provides). When the store is
# unconfigured or unreachable the poll is inconclusive: logged,
# silent, no wake — an undrained queue is never reported as drained.
set -euo pipefail
if (( $# )); then
  echo "usage: event-drain-detect.sh (no arguments)" >&2
  exit 2
fi
source "$HATCH_HOOK_RUNTIME"

state_file="$HOME/hooks/state/event-drain-due-kinds"
mkdir -p "$(dirname "$state_file")"

url="${TURSO_QUEUE_URL:-}"
token="${TURSO_QUEUE_TOKEN:-}"
if [ -z "$token" ] && [ -n "${EVENT_DRAIN_TOKEN_FILE:-}" ] && [ -f "${EVENT_DRAIN_TOKEN_FILE}" ]; then
  token="$(tr -d '[:space:]' <"$EVENT_DRAIN_TOKEN_FILE")"
fi

if [ -z "$url" ] || [ -z "$token" ]; then
  log "event-drain detector not configured" '{}'
  silent "detector not configured (TURSO_QUEUE_URL / token unset)" '{}'
  exit 0
fi

# One pipeline read: every drain-due:* watermark key currently set.
body='{"requests":[{"type":"execute","stmt":{"sql":"SELECT key FROM agent_watermarks WHERE key LIKE '"'"'drain-due:%'"'"' ORDER BY key","args":[]}},{"type":"close"}]}'
response="$(curl --fail --silent --show-error --max-time 15 \
  -H "Authorization: Bearer $token" -H 'Content-Type: application/json' \
  -d "$body" "${url%/}/v2/pipeline" 2>/dev/null)" || response=""
if [ -z "$response" ]; then
  log "event-drain signal fetch inconclusive" '{}'
  silent "signal fetch inconclusive" '{}'
  exit 0
fi

due="$(printf '%s' "$response" | python3 -c '
import json, sys
try:
    out = json.load(sys.stdin)
    rows = out["results"][0]["response"]["result"]["rows"]
    kinds = sorted(
        str(r[0]["value"]).removeprefix("drain-due:")
        for r in rows
        if r and r[0].get("type") == "text"
    )
    if any(k not in {"issue_new", "pr_open", "ci_failure", "mention", "pr_review"} for k in kinds):
        raise ValueError("unknown drain kind")
    print(",".join(kinds))
except Exception:
    print("FETCH-ERROR")
')"
if [ "$due" = "FETCH-ERROR" ]; then
  log "event-drain signal parse inconclusive" '{}'
  silent "signal parse inconclusive" '{}'
  exit 0
fi

last=""
if [ -f "$state_file" ]; then
  last="$(tr -d '[:space:]' <"$state_file")"
fi

if [ -z "$due" ]; then
  if [ -n "$last" ] && [ "${HATCH_HOOK_DRY_RUN:-0}" != "1" ]; then
    : >"$state_file"
  fi
  silent "no kinds due" '{}'
  exit 0
fi

# The mtime records the last wake, not every poll. Leave the previous
# state alone for transport failures and dry runs. The cooldown exceeds
# the hook's ten-minute timeout and limits retries during outages.
now=$(date +%s)
last_wake=$(stat -c %Y "$state_file" 2>/dev/null || echo 0)
if [ "$due" != "$last" ] || (( now < last_wake || now - last_wake >= 900 )); then
  if [ "${HATCH_HOOK_DRY_RUN:-0}" != "1" ]; then
    tmp=$(mktemp "${state_file}.XXXXXX")
    printf '%s' "$due" >"$tmp"
    mv -f "$tmp" "$state_file"
  fi
  kinds_json="$(printf '%s' "$due" | python3 -c 'import json,sys; print(json.dumps([k for k in sys.stdin.read().strip().split(",") if k]))')"
  wake "event drain due: $due" "{\"due_kinds\":$kinds_json}"
else
  silent "due set unchanged: $due" '{}'
fi
