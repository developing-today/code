#!/usr/bin/env bash
# Operator CLI contract: no arguments. Validate argc before any side effects.
# Run in a disposable Fleet Linux build image with node, bun, xvfb-run and
# Chromium/Godot runtime libraries installed. Downloads matching Godot 4.7.2
# engine/templates and pinned Playwright into a private temporary directory.
# ID_GODOT_PROJECT may select a temporary baseline project for failing-first runs.
# Capabilities travel only in environment variables and browser runtime memory.
set -euo pipefail
if [[ "$#" -ne 0 ]]; then
  echo "Usage: bash scripts/godot-sketch-presenter-smoke.sh (no arguments; unexpected: $1)" >&2
  exit 2
fi
if [[ "${ID_GODOT_RED_GREEN:-0}" == 1 && "${ID_GODOT_OMIT_EXPECTED_HASH:-0}" == 1 ]]; then
  echo 'godot-sketch-presenter-smoke: RED_GREEN and OMIT_EXPECTED_HASH are exclusive' >&2
  exit 2
fi
repo_root="$(git rev-parse --show-toplevel)"
if [[ "${ID_GODOT_PRESENTER_CALLBACK:-0}" == 1 ]]; then
  : "${ID_GODOT_SMOKE_TMP:?presenter preparation is missing}"
  : "${ID_WORLD_WS_URL:?host URL is missing}"
  : "${ID_WORLD_CAPABILITY:?capability is missing}"
  : "${ID_WORLD_NAME:?world is missing}"
  # Never enable shell tracing, browser tracing, HAR, console forwarding or raw
  # native log artifacts here. The helper emits only validated allowlisted data.
  if [[ "${ID_GODOT_RED_GREEN:-0}" == 1 ]]; then
    ID_GODOT_EXPECT_FAILURE=1 ID_GODOT_EXPORT_DIR="$ID_GODOT_SMOKE_TMP/export-red" \
      node "$ID_GODOT_SMOKE_TMP/runner.mjs"
  fi
  exec node "$ID_GODOT_SMOKE_TMP/runner.mjs"
fi
for tool in curl unzip sha256sum node bun python3 xvfb-run timeout; do
  if ! command -v "$tool" >/dev/null 2>&1; then
    echo "godot-sketch-presenter-smoke: required tool missing: $tool" >&2
    exit 1
  fi
done
umask 077
tmp="$(mktemp -d "${TMPDIR:-/tmp}/godot-presenter.XXXXXXXX")"
trap 'rm -rf "$tmp"' EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
mkdir -p "$tmp/project" "$tmp/export/web" "$tmp/data/godot/export_templates/4.7.2.stable"
cp -a "${ID_GODOT_PROJECT:-$repo_root/pkgs/id/presenters/godot}/." "$tmp/project/"
# Do not reuse imported resources or exports from another engine/source tree.
rm -rf "$tmp/project/.godot" "$tmp/project/build"
# Controlled negative oracle: reproduce only the missing join hash defect in
# an otherwise identical scene, retaining the same automation and draw code.
omit_join_hash() {
  python3 - "$1/main.gd" <<'PY'
import sys
from pathlib import Path
path = Path(sys.argv[1])
text = path.read_text()
line = '\t\t"expected_module_hash": active_module_hash,\n'
if text.count(line) != 1:
    raise SystemExit("negative oracle could not identify the join hash field")
path.write_text(text.replace(line, ''))
PY
}
if [[ "${ID_GODOT_OMIT_EXPECTED_HASH:-0}" == 1 ]]; then
  omit_join_hash "$tmp/project"
  export ID_GODOT_EXPECT_FAILURE=1
fi
release="https://github.com/godotengine/godot-builds/releases/download/4.7.2-stable"
curl -fsSL "$release/Godot_v4.7.2-stable_linux.x86_64.zip" -o "$tmp/engine.zip"
curl -fsSL "$release/Godot_v4.7.2-stable_export_templates.tpz" -o "$tmp/templates.tpz"
# Template digest was independently recorded by the slice-2 export receipt.
printf '%s  %s\n' f298490b8d44d934be425a5a65a51bf15f422428b229a06a6e11d9ffea248011 "$tmp/templates.tpz" | sha256sum -c -
unzip -q "$tmp/engine.zip" -d "$tmp"
engine="$tmp/Godot_v4.7.2-stable_linux.x86_64"
version="$("$engine" --version)"
if [[ "$version" != 4.7.2.stable.official.ed1daf0bf ]]; then
  echo 'godot-sketch-presenter-smoke: unexpected engine version' >&2
  exit 1
fi
unzip -q "$tmp/templates.tpz" 'templates/linux_debug.x86_64' 'templates/linux_release.x86_64' \
  'templates/web_nothreads_debug.zip' 'templates/web_nothreads_release.zip' -d "$tmp"
cp "$tmp/templates/"* "$tmp/data/godot/export_templates/4.7.2.stable/"
export XDG_DATA_HOME="$tmp/data"
"$engine" --headless --editor --path "$tmp/project" --quit
"$engine" --headless --path "$tmp/project" --export-debug Linux "$tmp/export/id-godot-shell.x86_64"
"$engine" --headless --path "$tmp/project" --export-debug Web "$tmp/export/web/index.html"
test -s "$tmp/export/id-godot-shell.x86_64"
test -s "$tmp/export/web/index.wasm"
# Optional before/after run reuses one host, engine and matching templates.
# The only mutation is omission of expected_module_hash from the join frame.
if [[ "${ID_GODOT_RED_GREEN:-0}" == 1 ]]; then
  cp -a "$tmp/project" "$tmp/project-red"
  omit_join_hash "$tmp/project-red"
  mkdir -p "$tmp/export-red/web"
  "$engine" --headless --editor --path "$tmp/project-red" --quit
  "$engine" --headless --path "$tmp/project-red" --export-debug Linux "$tmp/export-red/id-godot-shell.x86_64"
  "$engine" --headless --path "$tmp/project-red" --export-debug Web "$tmp/export-red/web/index.html"
  test -s "$tmp/export-red/id-godot-shell.x86_64"
  test -s "$tmp/export-red/web/index.wasm"
fi
printf '%s\n' '{"private":true,"dependencies":{"playwright":"1.58.2"}}' > "$tmp/package.json"
bun install --cwd "$tmp" --ignore-scripts
"$tmp/node_modules/.bin/playwright" install chromium
cp "$repo_root/scripts/godot-sketch-presenter-runner.mjs" "$tmp/runner.mjs"
cp "$repo_root/scripts/godot-websocket-metadata.mjs" "$tmp/godot-websocket-metadata.mjs"
cp "$repo_root/scripts/godot-web-diagnostics.mjs" "$tmp/godot-web-diagnostics.mjs"
cp "$repo_root/scripts/godot-websocket-proxy.mjs" "$tmp/godot-websocket-proxy.mjs"
# Export only credential-free binaries before starting the disposable host, so
# a failed scene oracle can be diagnosed without rebuilding the same source.
if [[ "${ID_GODOT_SAVE_RUNTIME:-0}" == 1 ]]; then
  artifact="$repo_root/fleet-output/godot-runtime"
  mkdir -p "$artifact"
  scene_dirs=(export)
  if [[ "${ID_GODOT_RED_GREEN:-0}" == 1 ]]; then scene_dirs+=(export-red); fi
  tar -czf "$artifact/scenes.tar.gz" -C "$tmp" "${scene_dirs[@]}"
  git rev-parse HEAD > "$artifact/source-sha.txt"
  printf '%s\n' "$version" > "$artifact/engine-version.txt"
  sha256sum "$tmp/engine.zip" "$tmp/templates.tpz" | sed "s|$tmp/||g" > "$artifact/engine-digests.txt"
  chmod 755 "$repo_root/fleet-output" "$artifact"
  chmod 644 "$artifact/scenes.tar.gz" "$artifact/source-sha.txt" "$artifact/engine-version.txt" "$artifact/engine-digests.txt"
fi
ID_GODOT_SMOKE_TMP="$tmp" ID_GODOT_PRESENTER_SMOKE=1 \
  bash "$repo_root/scripts/godot-sketch-host-smoke.sh"
