#!/usr/bin/env bash
# Claim the next code-g task and hand it off. This one-shot accepts no arguments;
# its complete CLI is checked before any filesystem or Fleet operation.
set -euo pipefail

usage() {
  printf 'usage: %s\n' "${0##*/}" >&2
  exit 2
}

if (($# != 0)); then
  printf '%s: unexpected argument: %s\n' "${0##*/}" "$1" >&2
  usage
fi

: "${HOME:?HOME must be set}"
HANDOFF="$HOME/tools/lane-handoff.sh"
if [[ ! -x $HANDOFF ]]; then
  printf '%s: handoff script is not executable: %s\n' "${0##*/}" "$HANDOFF" >&2
  exit 1
fi

if ! OUT="$(fleet queue claim --queue repo-health-code-pilot --worker repo-worker-code --lane code-g --lease-seconds 2700)"; then
  printf '%s: Fleet queue claim failed\n' "${0##*/}" >&2
  exit 1
fi

if ! jq -e 'type == "object"' >/dev/null <<<"$OUT"; then
  printf '%s: Fleet queue claim returned invalid JSON object\n' "${0##*/}" >&2
  exit 1
fi

if jq -e 'has("id") and .id == null' >/dev/null <<<"$OUT"; then
  printf 'NO_TASK\n'
  exit 0
fi

if ! TID="$(jq -er '.id | select(type == "number" and . == floor) | tostring' <<<"$OUT")"; then
  printf '%s: queue claim returned a non-numeric task id\n' "${0##*/}" >&2
  exit 1
fi
if ! ISS="$(jq -er '.payload.issue.number | select(type == "number" and . == floor) | tostring' <<<"$OUT")"; then
  printf '%s: queue claim returned a non-numeric issue number\n' "${0##*/}" >&2
  exit 1
fi

SUMMARY="$(mktemp "${TMPDIR:-/tmp}/lane-claim-summary.XXXXXX")"
trap 'rm -f "$SUMMARY"' EXIT
jq -r '
  def clipped: tojson | .[0:800];
  "ID \(.id)",
  "TITLE \(.title // "")",
  "KIND \(.payload.kind // "")",
  "ISSUE \(.payload.issue.number)",
  "ACCEPT \((.payload.acceptance // null) | clipped)",
  "SCOPE \((.payload.scope // null) | clipped)"
' <<<"$OUT" >"$SUMMARY"
cat "$SUMMARY"
"$HANDOFF" "$TID" "$ISS" x
