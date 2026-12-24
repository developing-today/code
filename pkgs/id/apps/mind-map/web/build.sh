#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export PATH="/home/antigravity/.local/bin:/usr/local/bun/bin:/opt/cargo/bin:/opt/nvm/current/bin:$PATH"
export ROC="${ROC:-roc}"
if [ ! -f ../../../examples/roc-web-wasm/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-web-wasm && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=mind-map-web.wasm
wasm-opt -Os --all-features mind-map-web.wasm -o mind-map-web.wasm.opt
mv mind-map-web.wasm.opt mind-map-web.wasm
wasm-tools strip mind-map-web.wasm -o mind-map-web.wasm.s
mv mind-map-web.wasm.s mind-map-web.wasm
wasm-tools validate mind-map-web.wasm
echo "Built mind-map-web.wasm (standalone roc-web-wasm module)"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget mind-map mind-map-web.wasm
