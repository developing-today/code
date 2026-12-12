#!/usr/bin/env bash
# Build all packaged Roc apps for the standalone `roc-web-wasm` browser
# platform and stage the resulting `.wasm` modules under `web/apps/`.
#
# Scans `../../apps/*/web/build.sh` automatically (supporting all 41+ apps
# as they are added), or builds only the app IDs passed as arguments.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"

mkdir -p web/apps

if [ ! -f targets/wasm32/host.wasm ]; then
  bash ./build-host.sh >/dev/null
fi

apps=()
if [ "$#" -gt 0 ]; then
  apps=("$@")
else
  while IFS= read -r build_script; do
    app_dir="$(dirname "$(dirname "$build_script")")"
    app_id="$(basename "$app_dir")"
    apps+=("$app_id")
  done < <(find ../../apps -mindepth 3 -maxdepth 3 -path '../../apps/*/web/build.sh' -type f | LC_ALL=C sort)
fi

if [ "${#apps[@]}" -eq 0 ]; then
  echo "No apps with web/build.sh found under ../../apps/" >&2
  exit 1
fi

built=0
failed=()
for app in "${apps[@]}"; do
  build_script="../../apps/$app/web/build.sh"
  if [ ! -f "$build_script" ]; then
    echo "=== Skipping $app (no web/build.sh) ==="
    continue
  fi
  echo "=== Building $app for roc-web-wasm ==="
  if (cd "../../apps/$app/web" && bash ./build.sh); then
    wasm_out="../../apps/$app/web/${app}-web.wasm"
    if [ -f "$wasm_out" ]; then
      cp "$wasm_out" "web/apps/${app}-web.wasm"
      built=$((built + 1))
    else
      echo "WARN: $app built without producing $wasm_out" >&2
      failed+=("$app")
    fi
  else
    echo "WARN: failed to build $app" >&2
    failed+=("$app")
  fi
done

echo "Staged $built standalone browser WASM module(s) in pkgs/id/examples/roc-web-wasm/web/apps/"
ls -lh web/apps/*.wasm 2>/dev/null || true

if [ "${#failed[@]}" -gt 0 ]; then
  echo "Failed apps (${#failed[@]}): ${failed[*]}" >&2
  exit 1
fi
