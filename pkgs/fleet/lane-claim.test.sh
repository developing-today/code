#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
SCRIPT="$SCRIPT_DIR/lane-claim.sh"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
CALLS="$TMP/fleet-called"
HANDOFF_MARKER="$TMP/handoff-called"
mkdir -p "$TMP/bin" "$TMP/home/tools"
cat >"$TMP/bin/fleet" <<'STUB'
#!/usr/bin/env bash
: >"$FLEET_CALL_MARKER"
printf '%s\n' "$FLEET_RESPONSE"
STUB
cat >"$TMP/home/tools/lane-handoff.sh" <<'STUB'
#!/usr/bin/env bash
printf '%s\n' "$*" >"$HANDOFF_MARKER"
STUB
chmod +x "$TMP/bin/fleet" "$TMP/home/tools/lane-handoff.sh"

if FLEET_CALL_MARKER="$CALLS" HOME="$TMP/no-home" PATH="$TMP/bin:$PATH" bash "$SCRIPT" unexpected >"$TMP/out" 2>"$TMP/err"; then
  printf 'lane-claim accepted an unexpected argument\n' >&2
  exit 1
fi
if [[ -e $CALLS ]]; then
  printf 'lane-claim called Fleet before rejecting its argument\n' >&2
  exit 1
fi
if ! grep -q 'unexpected argument: unexpected' "$TMP/err"; then
  printf 'lane-claim did not name the unexpected argument\n' >&2
  cat "$TMP/err" >&2
  exit 1
fi

FLEET_RESPONSE='{"id":42,"title":"test task","payload":{"kind":"triage","issue":{"number":123},"acceptance":["one check"],"scope":{"include":["one file"]}}}' \
  FLEET_CALL_MARKER="$CALLS" HANDOFF_MARKER="$HANDOFF_MARKER" HOME="$TMP/home" TMPDIR="$TMP" PATH="$TMP/bin:$PATH" \
  bash "$SCRIPT" >"$TMP/out" 2>"$TMP/err"
if [[ ! -e $CALLS || ! -e $HANDOFF_MARKER ]] || [[ "$(cat "$HANDOFF_MARKER")" != '42 123 x' ]]; then
  printf 'lane-claim did not hand off the validated numeric ids\n' >&2
  cat "$TMP/out" "$TMP/err" >&2
  exit 1
fi
if ! grep -q '^ID 42$' "$TMP/out" || ! grep -q '^ISSUE 123$' "$TMP/out"; then
  printf 'lane-claim summary did not include the validated ids\n' >&2
  cat "$TMP/out" >&2
  exit 1
fi
if find "$TMP" -maxdepth 1 -name 'lane-claim-summary.*' -print -quit | grep -q .; then
  printf 'lane-claim left a temporary summary behind\n' >&2
  exit 1
fi

printf 'lane-claim argument and handoff contract: passed\n'
