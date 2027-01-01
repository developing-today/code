#!/usr/bin/env bash
# Operator CLI contract: this smoke harness accepts no arguments. It checks
# argc before subprocesses, network access, temporary files, or host startup.
# Run from the repository root in the Fleet build image. Nix builds the pinned
# runtime derivation with its unrelated package test phase disabled; this smoke
# verifies the actual binary by hosting the app and joining its world.
set -euo pipefail

usage() {
  echo "Usage: bash scripts/godot-sketch-host-smoke.sh" >&2
  exit 2
}

if [[ $# -ne 0 ]]; then
  usage
fi

# Caller-set git redirection variables would anchor repo_root to
# another repository than the checkout this smoke was invoked in
# (#24108, the #23879 pattern): a leaked GIT_DIR/GIT_WORK_TREE makes
# rev-parse certify a decoy tree.
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_OBJECT_DIRECTORY \
  GIT_ALTERNATE_OBJECT_DIRECTORIES GIT_COMMON_DIR

repo_root="$(git rev-parse --show-toplevel)"
for tool in nix bun python3 curl tr sed; do
  if ! command -v "$tool" >/dev/null 2>&1; then
    echo "godot-sketch-host-smoke: required build tool is missing: $tool" >&2
    exit 1
  fi
done

umask 077
# TMPDIR is operator-controlled (#23927): a padded, relative, or
# non-directory value must fail named here, not as an obscure mktemp
# error or a tree created relative to cwd.
tmp_base="${TMPDIR:-/tmp}"
if [[ $tmp_base != /* || $tmp_base == *[[:space:]]* || ! -d $tmp_base ]]; then
  echo "godot-sketch-host-smoke: TMPDIR must be an absolute existing directory: '$tmp_base'" >&2
  exit 1
fi
tmp="$(mktemp -d "$tmp_base/godot-sketch-host.XXXXXXXX")"
if [[ -z $tmp || ! -d $tmp ]]; then
  echo "godot-sketch-host-smoke: mktemp did not create a temporary directory" >&2
  exit 1
fi
host_pid=""
cleanup() {
  if [[ -n $host_pid ]] && kill -0 "$host_pid" 2>/dev/null; then
    kill "$host_pid" 2>/dev/null || true
    wait "$host_pid" 2>/dev/null || true
  fi
  rm -rf "$tmp"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

admin_token="$(python3 -c 'import secrets; print(secrets.token_hex(32))')"
# Trim all whitespace/CR and shape-validate the pin (#23927): a padded
# or empty roc-version must be a named pin error, not a curl 404.
roc_tag="$(tr -d ' \t\r\n' <"$repo_root/pkgs/id/nix/roc-version")"
if [[ ! $roc_tag =~ ^nightly-[A-Za-z0-9._-]+$ ]]; then
  echo "godot-sketch-host-smoke: malformed roc-version pin: '$roc_tag'" >&2
  exit 1
fi
# Use the same fixed-output Roc archive (including its platform-specific
# SHA-256) and locked Zig as the ID build. Nix rejects a bad archive before
# installation. Verify the executable's own version before running a build.
if ! toolchain="$(
  cd "$repo_root" &&
    nix build --no-link --print-out-paths --impure --expr '
      let
        id = builtins.getFlake (toString ./pkgs/id);
        pkgs = import id.inputs.nixpkgs { system = "x86_64-linux"; };
      in pkgs.buildEnv {
        name = "godot-sketch-tools";
        paths = [ (pkgs.callPackage ./pkgs/id/nix/roc.nix {}) pkgs.zig_0_16 ];
        pathsToLink = [ "/bin" ];
      }
    '
)"; then
  echo "godot-sketch-host-smoke: pinned Roc and Zig toolchain build failed" >&2
  exit 1
fi
if [[ -z $toolchain || ! -x $toolchain/bin/roc || ! -x $toolchain/bin/zig ]]; then
  echo "godot-sketch-host-smoke: pinned toolchain missing roc or zig" >&2
  exit 1
fi
roc_bin="$toolchain/bin/roc"
roc_version="$("$roc_bin" version)"
if [[ $roc_version != "Roc compiler version $roc_tag" ]]; then
  echo "godot-sketch-host-smoke: expected pinned Roc $roc_tag, got $roc_version" >&2
  exit 1
fi
zig_bin="$toolchain/bin/zig"
zig_version="$("$zig_bin" version)"
if [[ $zig_version != "0.16.0" ]]; then
  echo "godot-sketch-host-smoke: expected pinned Zig 0.16.0, got $zig_version" >&2
  exit 1
fi
world="lobby"
port_pair="$(
  python3 - <<'PY'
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
if ! (cd "$tmp/pkgs/id/examples/roc-world" &&
  ZIG_GLOBAL_CACHE_DIR="$tmp/zig-cache" ZIG="$zig_bin" bash ./build-host.sh) >"$tmp/sketch-build.log" 2>&1; then
  echo "godot-sketch-host-smoke: Roc host adapter build failed; diagnostics follow" >&2
  tail -n 80 "$tmp/sketch-build.log" >&2
  exit 1
fi
if ! (cd "$sketch_root/program" &&
  "$roc_bin" build main.roc --target=wasm32 --wasm-memory=8454144 --output=sketch.wasm) \
  >"$tmp/sketch-build.log" 2>&1; then
  echo "godot-sketch-host-smoke: Sketch Roc build failed; diagnostics follow" >&2
  tail -n 80 "$tmp/sketch-build.log" >&2
  exit 1
fi
sketch_wasm="$sketch_root/program/sketch.wasm"
test -s "$sketch_wasm" || {
  echo "godot-sketch-host-smoke: Sketch build did not produce sketch.wasm" >&2
  exit 1
}

if [[ -n ${ID_GODOT_HOST_BIN:-} ]]; then
  id_bin="$ID_GODOT_HOST_BIN"
else
  id_expression="let flake = builtins.getFlake \"path:$repo_root?dir=pkgs/id\"; in flake.packages.x86_64-linux.id-web.overrideAttrs (_: { doCheck = false; })"
  if ! id_package="$(nix build --impure --expr "$id_expression" --no-link --print-out-paths)"; then
    echo "godot-sketch-host-smoke: pinned ID runtime build failed; package tests are disabled for this smoke" >&2
    exit 1
  fi
  id_bin="$id_package/bin/id"
fi
test -x "$id_bin" || {
  echo "godot-sketch-host-smoke: pinned ID runtime output has no executable id binary" >&2
  exit 1
}

# Preserve the exact runtime closure before any credentials enter a process.
# Fleet publishes this directory even if the later presenter oracle fails.
if [[ ${ID_GODOT_SAVE_RUNTIME:-0} == 1 ]]; then
  host_source_sha="${ID_GODOT_HOST_SOURCE_SHA:-$(git rev-parse HEAD)}"
  if [[ ! $host_source_sha =~ ^[0-9a-f]{40}$ ]]; then
    echo 'godot-sketch-host-smoke: runtime source SHA must be 40 lowercase hexadecimal characters' >&2
    exit 1
  fi
  runtime_artifact="$repo_root/fleet-output/godot-runtime"
  mkdir -p "$runtime_artifact"
  runtime_package="$(dirname "$(dirname "$(readlink -f "$id_bin")")")"
  if [[ $runtime_package != /nix/store/* ]]; then
    echo 'godot-sketch-host-smoke: runtime artifact requires a Nix store binary' >&2
    exit 1
  fi
  mapfile -t closure < <(nix-store --query --requisites "$runtime_package")
  nix-store --export "${closure[@]}" | gzip >"$runtime_artifact/host-closure.nar.gz"
  printf '%s\n' "$runtime_package" >"$runtime_artifact/host-store-path.txt"
  printf '%s\n' "$host_source_sha" >"$runtime_artifact/host-source-sha.txt"
  # The workflow uploader runs outside the root-owned build container. These
  # files contain binaries/provenance only; never broaden the private host dir.
  chmod 755 "$repo_root/fleet-output" "$runtime_artifact"
  chmod 644 "$runtime_artifact/host-closure.nar.gz" "$runtime_artifact/host-store-path.txt" "$runtime_artifact/host-source-sha.txt"
fi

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
  if curl --max-time 1 -fsS -o /dev/null "http://127.0.0.1:$web_port/" 2>/dev/null; then
    host_ready=1
    break
  fi
  if ! kill -0 "$host_pid" 2>/dev/null; then
    break
  fi
  sleep 1
done
if [[ $host_ready -ne 1 ]]; then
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
if [[ -z $capability ]]; then
  echo "godot-sketch-host-smoke: ID invite command returned an empty capability" >&2
  tail -n 80 "$tmp/invite.log" >&2
  exit 1
fi

cat >"$tmp/ws-smoke.mjs" <<'JS'
const url = process.env.ID_WORLD_WS_URL;
const capability = process.env.ID_WORLD_CAPABILITY;
const world = process.env.ID_WORLD_NAME;
if (!url || !capability || !world) throw new Error("host URL, world, or capability is missing");

const releaseUrl = new URL(url);
releaseUrl.protocol = releaseUrl.protocol === "wss:" ? "https:" : "http:";
releaseUrl.pathname = "/api/world/current-release";
releaseUrl.search = "";
releaseUrl.searchParams.set("world", world);
const releaseResponse = await fetch(releaseUrl, {
  headers: { authorization: `Bearer ${capability}` },
});
if (!releaseResponse.ok) throw new Error("active module preflight was refused");
const releaseProof = await releaseResponse.json();
const expectedModuleHash = releaseProof.active_module_hash;
if (typeof expectedModuleHash !== "string" || expectedModuleHash.length === 0 || expectedModuleHash.length > 64) {
  throw new Error("active module preflight omitted its module hash");
}

const ws = new WebSocket(url);
const report = { ws_url: url, active_module_hash: expectedModuleHash, snapshot: null, view_data: null };
let finished = false;
let resizeSent = false;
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
    world,
    expected_module_hash: expectedModuleHash,
    after: null,
    screen_patches: false,
    screen_msgpack: false,
    screen_compress: false,
  }));
});

ws.addEventListener("message", async (event) => {
  let text;
  if (typeof event.data === "string") text = event.data;
  else if (event.data instanceof ArrayBuffer) text = new TextDecoder().decode(event.data);
  else if (event.data instanceof Blob) text = await event.data.text();
  else return fail("received a non-text shell frame");

  let frame;
  try { frame = JSON.parse(text); } catch { return fail("received invalid JSON from /ws/world"); }
  if (frame.type === "error") {
    const detail = String(frame.code ?? frame.message ?? frame.error ?? "").toLowerCase();
    const reason = detail.includes("capability") ? "capability" :
      detail.includes("world") ? "world-routing" :
      detail.includes("first frame must be a valid join") ? "invalid-first-frame" :
      detail.includes("timed out waiting for join") ? "join-timeout" :
      detail.includes("join denied") ? "join-denied" :
      detail.includes("join") ? "join-frame" :
      detail.includes("admin") ? "admin" : "unspecified";
    return fail(`host refused the shell session (${reason})`);
  }
  if (frame.type === "snapshot" && frame.snapshot && typeof frame.snapshot === "object") {
    report.snapshot = {
      world_id: frame.snapshot.world_id ?? null,
      current_sequence: frame.snapshot.current_sequence ?? null,
    };
    if (!resizeSent) {
      resizeSent = true;
      ws.send(JSON.stringify({ type: "resize", width: 80, height: 25 }));
    }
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
  ID_WORLD_NAME="$world" \
  bun "$tmp/ws-smoke.mjs")"

# Opt-in actual Godot export/GUI verification while this same fixture is live.
# The callback receives credentials only in its environment, never its argv.
if [[ ${ID_GODOT_PRESENTER_SMOKE:-0} == 1 ]]; then
  ID_GODOT_PRESENTER_CALLBACK=1 \
    ID_WORLD_WS_URL="ws://127.0.0.1:$web_port/ws/world" \
    ID_WORLD_CAPABILITY="$capability" ID_WORLD_NAME="$world" \
    ID_GODOT_HOST_REPORT="$report_json" \
    bash "$repo_root/scripts/godot-sketch-presenter-smoke.sh"
fi

output_dir="$repo_root/fleet-output/godot-sketch-host-smoke"
mkdir -p "$output_dir"
chmod 755 "$repo_root/fleet-output" "$output_dir"
stop_host() {
  if [[ -n $host_pid ]] && kill -0 "$host_pid" 2>/dev/null; then
    kill "$host_pid" 2>/dev/null || true
    wait "$host_pid" 2>/dev/null || true
  fi
  host_pid=""
}
stop_host
rm -rf "$tmp"
trap - EXIT INT TERM
unset admin_token capability

rust_toolchain="$(sed -n 's/^channel = "\([^"]*\)".*/\1/p' "$repo_root/pkgs/id/rust-toolchain.toml")"
python3 - "$report_json" "$output_dir/receipt.json" "$host_id" "$world" "$web_port" "$iroh_port" "$roc_version" "$zig_version" "$rust_toolchain" <<'PY'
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
    "zig_version": sys.argv[8],
    "rust_toolchain": sys.argv[9],
    "admin_token": "ephemeral; not recorded",
    "capability": "spectator; expires in 1h; 10 uses; not recorded",
    "cleanup": "host process and temporary data removed before receipt write",
})
receipt_path = Path(sys.argv[2])
receipt_path.write_text(json.dumps(report, indent=2) + "\n")
receipt_path.chmod(0o644)
print(json.dumps(report))
PY
