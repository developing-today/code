#!/usr/bin/env bash
# agy-auth-verify.sh — boot-time / daily check that `agy` is authenticated.
# Verdict (one line, appended): "<ISO ts> OK|FAIL <detail>"
# Log: ~/.local/state/fleet/agy-auth-verify.log — readable by the fleet.
# Auth proof = an ACP initialize + session/new round trip against `agy acp`
# (session/new only succeeds with a live stored credential). No token or
# credential material is ever printed or written.
set -u
LOG="$HOME/.local/state/fleet/agy-auth-verify.log"
mkdir -p "$(dirname "$LOG")"
TS=$(date -u +%FT%TZ)
AGY=${AGY:-/etc/profiles/per-user/user/bin/agy}
[ -x "$AGY" ] || AGY=$(command -v agy || true)
if [ -z "${AGY:-}" ]; then
  echo "$TS FAIL agy-not-installed" >>"$LOG"
  exit 1
fi
TMP_DIR=$(mktemp -d "${TMPDIR:-/tmp}/agy-auth-verify.XXXXXX") || exit 1
OUT="$TMP_DIR/out"
ERR="$TMP_DIR/err"
FIFO="$TMP_DIR/acp.fifo"
PID=
FIFO_OPEN=0
cleanup() {
  if [ -n "$PID" ]; then
    kill "$PID" 2>/dev/null || true
    wait "$PID" 2>/dev/null || true
  fi
  if [ "$FIFO_OPEN" -eq 1 ]; then
    exec 9>&- 2>/dev/null || true
  fi
  rm -rf -- "$TMP_DIR"
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM

# mktemp -d creates a private (0700) parent atomically, so no other local
# user can substitute the FIFO pathname before mkfifo creates it.
if ! mkfifo "$FIFO"; then
  echo "$TS FAIL fifo-create" >>"$LOG"
  exit 1
fi
timeout 45 "$AGY" acp <"$FIFO" >"$OUT" 2>"$ERR" &
PID=$!
exec 9>"$FIFO"
FIFO_OPEN=1
printf '%s\n' '{"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":1,"clientCapabilities":{"fs":{"readTextFile":false,"writeTextFile":false},"terminal":false},"clientInfo":{"name":"agy-auth-verify","version":"1.0"}}}' >&9
sleep 4
printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"session/new","params":{"cwd":"/home/user","mcpServers":[]}}' >&9
sleep 8
exec 9>&-
FIFO_OPEN=0
kill $PID 2>/dev/null
wait $PID 2>/dev/null
PID=
if grep -q '"sessionId"' "$OUT"; then
  TIER=$(grep -o '"name":"[^"]*Quota[^"]*"' "$OUT" | head -1 | cut -d'"' -f4)
  echo "$TS OK session-created tier=${TIER:-unknown}" >>"$LOG"
  exit 0
fi
REASON=$(grep -o '"message":"[^"]*"' "$OUT" "$ERR" 2>/dev/null | head -1 | cut -d'"' -f4)
echo "$TS FAIL no-session ${REASON:-no-response}" >>"$LOG"
exit 1
