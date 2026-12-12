#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export PATH="/home/antigravity/.local/bin:/usr/local/bun/bin:/opt/cargo/bin:/opt/nvm/current/bin:$PATH"
export ROC="${ROC:-roc}"
if [ ! -f ../../../examples/roc-world/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-world && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=mind-map.wasm
wasm-opt -Os --all-features mind-map.wasm -o mind-map.wasm.opt
mv mind-map.wasm.opt mind-map.wasm
wasm-tools strip mind-map.wasm -o mind-map.wasm.s
mv mind-map.wasm.s mind-map.wasm
wasm-tools validate mind-map.wasm
echo "Built mind-map.wasm (import-free Roc world module)"
