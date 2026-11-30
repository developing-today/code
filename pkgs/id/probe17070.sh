#!/usr/bin/env bash
# Probe 17070-B: binary-level serve lifecycle, no browser.
# create+save via API in process 1, SIGTERM, inspect on-disk store,
# restart process 2, check name resolution via /api/files and /edit.
set -u
BIN="${1:-${CARGO_TARGET_DIR:-$PWD/target}/debug/id}"
PORT=14811
ORIGIN="http://localhost:$PORT"
DIR="$(mktemp -d /tmp/probe17070-XXXXXX)"
NAME="probe-$RANDOM-$$.txt"
echo "[probeB] dir=$DIR name=$NAME bin=$BIN"
ls -la "$DIR"

start_server() {
  "$BIN" --data-dir "$DIR" serve --web --port "$PORT" --no-mdns --no-relay --no-gossip >"$DIR/server$1.log" 2>&1 &
  SRV=$!
  for i in $(seq 1 120); do
    curl -sf "$ORIGIN/files" >/dev/null 2>&1 && { echo "[probeB] server $1 up pid=$SRV"; return 0; }
    kill -0 $SRV 2>/dev/null || { echo "[probeB] server $1 died"; tail -30 "$DIR/server$1.log"; return 1; }
    sleep 0.5
  done
  echo "[probeB] server $1 never came up"; tail -30 "$DIR/server$1.log"; return 1
}

start_server 1 || exit 1
NEWRESP=$(curl -s -X POST "$ORIGIN/api/new" -H 'content-type: application/json' -d "{\"name\":\"$NAME\"}")
echo "[probeB] new: $NEWRESP"
NEWHASH=$(echo "$NEWRESP" | sed -n 's/.*"hash":"\([^"]*\)".*/\1/p')
HASH=$(curl -s -X POST "$ORIGIN/api/save" -H 'content-type: application/json' -d "{\"doc_id\":\"$NEWHASH\",\"name\":\"$NAME\",\"doc\":{\"type\":\"doc\",\"content\":[{\"type\":\"code_block\",\"content\":[{\"type\":\"text\",\"text\":\"base-$NAME\"}]}]}}" | tee /dev/stderr | sed -n 's/.*"hash":"\([^"]*\)".*/\1/p')
echo "[probeB] save hash=$HASH"
echo "[probeB] p1 /api/files has-name: $(curl -s "$ORIGIN/api/files" | grep -c "$NAME")"
echo "[probeB] p1 /edit doc-id: $(curl -s "$ORIGIN/edit/$NAME" | grep -o 'data-doc-id="[^"]*"' | head -1)"
echo "[probeB] sleeping ${PROBE_DELAY:-0}s before SIGTERM"; sleep "${PROBE_DELAY:-0}"

kill -TERM $SRV; wait $SRV 2>/dev/null; echo "[probeB] p1 exit=$?"
sleep 1
find "$DIR/.iroh-store" -type f | head -20
if grep -q "$NAME" "$DIR/.iroh-store/blobs.db" 2>/dev/null; then echo "[probeB] blobs.db CONTAINS name after SIGTERM"; else echo "[probeB] blobs.db MISSING name after SIGTERM"; fi

start_server 2 || exit 1
grep -i "mode:" "$DIR/server2.log" | head -2
echo "[probeB] p2 /api/files: $(curl -s "$ORIGIN/api/files" | head -c 400)"
echo "[probeB] p2 /api/files has-name: $(curl -s "$ORIGIN/api/files" | grep -c "$NAME")"
echo "[probeB] p2 /edit doc-id: $(curl -s "$ORIGIN/edit/$NAME" | grep -o 'data-doc-id="[^"]*"' | head -1)"
kill -TERM $SRV; wait $SRV 2>/dev/null
echo "[probeB] done"
