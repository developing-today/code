#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export PATH="/home/antigravity/.local/bin:/usr/local/bun/bin:/opt/cargo/bin:/opt/nvm/current/bin:$PATH"
export ROC="${ROC:-roc}"
if [ ! -f ../../../examples/roc-world/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-world && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=instagram.wasm
wasm-opt -Os --all-features instagram.wasm -o instagram.wasm.opt
mv instagram.wasm.opt instagram.wasm
wasm-tools strip instagram.wasm -o instagram.wasm.s
mv instagram.wasm.s instagram.wasm
wasm-tools validate instagram.wasm
echo "Built instagram.wasm (import-free Roc world module)"
