#!/usr/bin/env bash
# Build all packaged Roc apps for the standalone `roc-web-wasm` browser
# platform and stage the resulting `.wasm` modules under `web/apps/`.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"

apps=(
  tic-tac-toe
  space-invaders
  checkers
  chess
)

mkdir -p web/apps
bash ./build-host.sh >/dev/null

for app in "${apps[@]}"; do
  echo "=== Building $app for roc-web-wasm ==="
  (cd "../../apps/$app/web" && bash ./build.sh)
  cp "../../apps/$app/web/${app}-web.wasm" "web/apps/${app}-web.wasm"
done

echo "Staged standalone browser WASM modules in pkgs/id/examples/roc-web-wasm/web/apps/"
ls -lh web/apps/*.wasm
