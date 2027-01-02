#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export PATH="/home/antigravity/.local/bin:/usr/local/bun/bin:/opt/cargo/bin:/opt/nvm/current/bin:$PATH"
export ROC="${ROC:-roc}"
if [ ! -f ../../../examples/roc-web-wasm/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-web-wasm && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=forums-web.wasm
wasm-opt -Os --all-features forums-web.wasm -o forums-web.wasm.opt
mv forums-web.wasm.opt forums-web.wasm
wasm-tools strip forums-web.wasm -o forums-web.wasm.s
mv forums-web.wasm.s forums-web.wasm
wasm-tools validate forums-web.wasm
echo "Built forums-web.wasm (standalone roc-web-wasm module)"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget forums forums-web.wasm
