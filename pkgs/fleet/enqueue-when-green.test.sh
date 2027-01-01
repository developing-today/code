#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
SCRIPT="$SCRIPT_DIR/enqueue-when-green.sh"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
CALLS="$TMP/fleet-calls"
mkdir -p "$TMP/bin"
cat >"$TMP/bin/fleet" <<'STUB'
#!/usr/bin/env bash
printf '%s\n' "$*" >>"$FLEET_CALL_MARKER"
if [[ "${1:-}" == 'pr' && "${2:-}" == 'view' ]]; then
  if [[ "$*" == *'--json id'* ]]; then
    printf '{"id":"PR_NODE_123"}\n'
  elif [[ "${FLEET_CHECK_STATUS:-pending}" == 'green' ]]; then
    printf '{"statusCheckRollup":[{"name":"chosen check","status":"COMPLETED","conclusion":"SUCCESS"}]}\n'
  else
    printf '{"statusCheckRollup":[{"name":"chosen check","status":"IN_PROGRESS","conclusion":null}]}\n'
  fi
  exit 0
fi
if [[ "${1:-}" == 'gh' && "${2:-}" == 'api' && "${3:-}" == 'graphql' ]]; then
  printf '{"data":{"enqueuePullRequest":{"mergeQueueEntry":{"position":4}}}}\n'
  exit 0
fi
printf 'unexpected Fleet command: %s\n' "$*" >&2
exit 1
STUB
chmod +x "$TMP/bin/fleet"

for args in '' '123 extra'; do
  # Intentional word splitting exercises separate command-line arguments.
  # shellcheck disable=SC2086
  if FLEET_CALL_MARKER="$CALLS" PATH="$TMP/bin:$PATH" bash "$SCRIPT" $args >"$TMP/out" 2>"$TMP/err"; then
    printf 'enqueue-when-green accepted invalid arguments: %s\n' "$args" >&2
    exit 1
  fi
  if [[ -e $CALLS ]]; then
    printf 'enqueue-when-green called Fleet before rejecting arguments: %s\n' "$args" >&2
    exit 1
  fi
done

if FLEET_CALL_MARKER="$CALLS" PATH="$TMP/bin:$PATH" bash "$SCRIPT" 123 --repo developing-today/code --check 'chosen check' --max-polls 1 --sleep 0 >"$TMP/out" 2>"$TMP/err"; then
  printf 'enqueue-when-green reported success on timeout\n' >&2
  exit 1
fi
if ! grep -q 'TIMEOUT waiting for check' "$TMP/err"; then
  printf 'enqueue-when-green did not report its timeout\n' >&2
  cat "$TMP/err" >&2
  exit 1
fi
if [[ "$(wc -l <"$CALLS")" -ne 1 ]]; then
  printf 'enqueue-when-green made unexpected Fleet calls during timeout\n' >&2
  cat "$CALLS" >&2
  exit 1
fi

: >"$CALLS"
if ! FLEET_CALL_MARKER="$CALLS" FLEET_CHECK_STATUS=green PATH="$TMP/bin:$PATH" bash "$SCRIPT" 123 --repo developing-today/code --check 'chosen check' --max-polls 1 --sleep 0 >"$TMP/out" 2>"$TMP/err"; then
  printf 'enqueue-when-green failed to enqueue a green PR\n' >&2
  cat "$TMP/err" >&2
  exit 1
fi
if ! grep -q 'mergeQueueEntry' "$TMP/out" || ! grep -q 'gh api graphql' "$CALLS"; then
  printf 'enqueue-when-green did not use Fleet GitHub API for enqueue\n' >&2
  cat "$TMP/out" "$CALLS" >&2
  exit 1
fi

printf 'enqueue-when-green argument, timeout, and enqueue contracts: passed\n'
