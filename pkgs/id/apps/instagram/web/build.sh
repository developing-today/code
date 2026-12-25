#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export PATH="/home/antigravity/.local/bin:/usr/local/bun/bin:/opt/cargo/bin:/opt/nvm/current/bin:$PATH"
export ROC="${ROC:-roc}"
if [ ! -f ../../../examples/roc-web-wasm/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-web-wasm && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=instagram-web.wasm
wasm-opt -Os --all-features instagram-web.wasm -o instagram-web.wasm.opt
mv instagram-web.wasm.opt instagram-web.wasm
wasm-tools strip instagram-web.wasm -o instagram-web.wasm.s
mv instagram-web.wasm.s instagram-web.wasm
wasm-tools validate instagram-web.wasm
echo "Built instagram-web.wasm (standalone roc-web-wasm module)"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget instagram instagram-web.wasm
