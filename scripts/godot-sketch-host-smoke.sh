#!/usr/bin/env bash
# Operator CLI contract: this smoke harness accepts no arguments. It checks
# argc before subprocesses, network access, temporary files, or host startup.
# Run from the repository root inside `nix develop ./pkgs/id`.
set -euo pipefail

usage() {
  echo "Usage: bash scripts/godot-sketch-host-smoke.sh" >&2
  exit 2
}

if [[ "$#" -ne 0 ]]; then
  usage
fi

repo_root="$(git rev-parse --show-toplevel)"
for tool in nix roc zig wasm-opt wasm-tools bun python3 curl; do
  if ! command -v "$tool" >/dev/null 2>&1; then
    echo "godot-sketch-host-smoke: required tool is missing from the pinned ID dev shell: $tool" >&2
    exit 1
  fi
done

umask 077
tmp="$(mktemp -d "${TMPDIR:-/tmp}/godot-sketch-host.XXXXXXXX")"
host_pid=""
cleanup() {
  if [[ -n "$host_pid" ]] && kill -0 "$host_pid" 2>/dev/null; then
    kill "$host_pid" 2>/dev/null || true
    wait "$host_pid" 2>/dev/null || true
  fi
  rm -rf "$tmp"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

admin_token="$(python3 -c 'import secrets; print(secrets.token_hex(32))')"
roc_version="$(roc version)"
wasm_opt_version="$(wasm-opt --version | head -n 1)"
wasm_tools_version="$(wasm-tools --version)"
world="lobby"
port_pair="$(python3 - <<'PY'
import socket

sockets = [socket.socket(socket.AF_INET, socket.SOCK_STREAM) for _ in range(2)]
try:
    for sock in sockets:
        sock.bind(("127.0.0.1", 0))
    print(*(sock.getsockname()[1] for sock in sockets))
finally:
    for sock in sockets:
        sock.close()
PY
)"
read -r web_port iroh_port <<<"$port_pair"

# Build the unmodified app source in a temporary copy. The checked-in app
# build script also creates its Roc host adapter beside the copied sources.
sketch_root="$tmp/pkgs/id/apps/sketch"
mkdir -p "$tmp/pkgs/id/apps" "$tmp/pkgs/id/examples"
cp -a "$repo_root/pkgs/id/apps/sketch" "$tmp/pkgs/id/apps/sketch"
cp -a "$repo_root/pkgs/id/examples/roc-world" "$tmp/pkgs/id/examples/roc-world"
if ! (cd "$sketch_root/program" && bash ./build.sh) >"$tmp/sketch-build.log" 2>&1; then
  echo "godot-sketch-host-smoke: Sketch Roc build failed; diagnostics follow" >&2
  tail -n 80 "$tmp/sketch-build.log" >&2
  exit 1
fi
sketch_wasm="$sketch_root/program/sketch.wasm"
test -s "$sketch_wasm" || {
  echo "godot-sketch-host-smoke: Sketch build did not produce sketch.wasm" >&2
  exit 1
}

id_package="$(nix build "$repo_root/pkgs/id#id-web" --no-link --print-out-paths)"
id_bin="$id_package/bin/id"
test -x "$id_bin" || {
  echo "godot-sketch-host-smoke: Nix id-web output has no executable id binary" >&2
  exit 1
}

host_data="$tmp/host"
guest_data="$tmp/guest"
mkdir -p "$host_data" "$guest_data"
ID_WORLD_ADMIN_TOKEN="$admin_token" "$id_bin" \
  --data-dir "$host_data" serve \
  --web --bind 127.0.0.1 --port "$web_port" \
  --iroh-port "$iroh_port" --no-relay --no-gossip --no-mdns \
  --world --world-module "$sketch_wasm" \
  >"$tmp/host.log" 2>&1 &
host_pid=$!

host_ready=0
for _attempt in $(seq 1 30); do
  if curl --max-time 1 -fsS -o /dev/null "http://127.0.0.1:$web_port/"; then
    host_ready=1
    break
  fi
  if ! kill -0 "$host_pid" 2>/dev/null; then
    break
  fi
  sleep 1
done
if [[ "$host_ready" -ne 1 ]]; then
  echo "godot-sketch-host-smoke: temporary ID Web host did not become ready" >&2
  tail -n 80 "$tmp/host.log" >&2
  exit 1
fi

host_id="$("$id_bin" --data-dir "$host_data" id)"
if ! capability="$(ID_WORLD_ADMIN_TOKEN="$admin_token" "$id_bin" \
  --data-dir "$guest_data" world invite "$host_id" \
  --name godot-sketch-smoke --role spectator --world "$world" \
  --addr "127.0.0.1:$iroh_port" --no-relay \
  --expires-in 1h --uses 10 2>"$tmp/invite.log")"; then
  echo "godot-sketch-host-smoke: spectator invite failed" >&2
  tail -n 80 "$tmp/invite.log" >&2
  exit 1
fi
if [[ -z "$capability" ]]; then
  echo "godot-sketch-host-smoke: ID invite command returned an empty capability" >&2
  tail -n 80 "$tmp/invite.log" >&2
  exit 1
fi

cat >"$tmp/ws-smoke.mjs" <<'JS'
const url = process.env.ID_WORLD_WS_URL;
const capability = process.env.ID_WORLD_CAPABILITY;
if (!url || !capability) throw new Error("host URL or capability is missing");

const ws = new WebSocket(url);
const report = { ws_url: url, snapshot: null, view_data: null };
let finished = false;
const fail = (message) => {
  if (finished) return;
  finished = true;
  clearTimeout(timer);
  console.error(message);
  ws.close();
  process.exit(1);
};
const timer = setTimeout(() => fail("timed out waiting for Sketch snapshot and view"), 15_000);

ws.addEventListener("open", () => {
  ws.send(JSON.stringify({
    type: "join",
    capability,
    after: null,
    screen_patches: false,
    screen_msgpack: false,
    screen_compress: false,
  }));
  ws.send(JSON.stringify({ type: "resize", width: 80, height: 25 }));
});

ws.addEventListener("message", async (event) => {
  let text;
  if (typeof event.data === "string") text = event.data;
  else if (event.data instanceof ArrayBuffer) text = new TextDecoder().decode(event.data);
  else if (event.data instanceof Blob) text = await event.data.text();
  else return fail("received a non-text shell frame");

  let frame;
  try { frame = JSON.parse(text); } catch { return fail("received invalid JSON from /ws/world"); }
  if (frame.type === "error") return fail("host refused the shell session");
  if (frame.type === "snapshot" && frame.snapshot && typeof frame.snapshot === "object") {
    report.snapshot = {
      world_id: frame.snapshot.world_id ?? null,
      current_sequence: frame.snapshot.current_sequence ?? null,
    };
  }
  if (frame.type === "view" && typeof frame.data === "string") report.view_data = frame.data;
  if (!report.snapshot || report.view_data === null) return;
  for (const marker of ["Sketch Canvas", "visible=0", "tombstones=0", "outcome=init"]) {
    if (!report.view_data.includes(marker)) return fail(`initial Sketch view is missing ${marker}`);
  }
  finished = true;
  clearTimeout(timer);
  console.log(JSON.stringify(report));
  ws.close();
  process.exit(0);
});

ws.addEventListener("error", () => fail("WebSocket transport error"));
ws.addEventListener("close", (event) => {
  if (!finished) fail(`WebSocket closed before the Sketch view (code ${event.code})`);
});
JS

report_json="$(ID_WORLD_WS_URL="ws://127.0.0.1:$web_port/ws/world" \
ID_WORLD_CAPABILITY="$capability" \
  bun "$tmp/ws-smoke.mjs")"

output_dir="${FLEET_OUTPUT_DIR:-$repo_root/fleet-output}/godot-sketch-host-smoke"
mkdir -p "$output_dir"
stop_host() {
  if [[ -n "$host_pid" ]] && kill -0 "$host_pid" 2>/dev/null; then
    kill "$host_pid" 2>/dev/null || true
    wait "$host_pid" 2>/dev/null || true
  fi
  host_pid=""
}
stop_host
rm -rf "$tmp"
trap - EXIT INT TERM
unset admin_token capability

python3 - "$report_json" "$output_dir/receipt.json" "$host_id" "$world" "$web_port" "$iroh_port" "$roc_version" "$wasm_opt_version" "$wasm_tools_version" <<'PY'
import json
import sys
from pathlib import Path

report = json.loads(sys.argv[1])
report.update({
    "host_node_id": sys.argv[3],
    "world": sys.argv[4],
    "web_port": int(sys.argv[5]),
    "iroh_port": int(sys.argv[6]),
    "roc_version": sys.argv[7],
    "wasm_opt_version": sys.argv[8],
    "wasm_tools_version": sys.argv[9],
    "admin_token": "ephemeral; not recorded",
    "capability": "spectator; expires in 1h; 10 uses; not recorded",
    "cleanup": "host process and temporary data removed before receipt write",
})
Path(sys.argv[2]).write_text(json.dumps(report, indent=2) + "\n")
print(json.dumps(report))
PY
