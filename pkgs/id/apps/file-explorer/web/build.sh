#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export PATH="/home/antigravity/.local/bin:/usr/local/bun/bin:/opt/cargo/bin:/opt/nvm/current/bin:$PATH"
export ROC="${ROC:-roc}"
if [ ! -f ../../../examples/roc-web-wasm/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-web-wasm && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=file-explorer-web.wasm
wasm-opt -Os --all-features file-explorer-web.wasm -o file-explorer-web.wasm.opt
mv file-explorer-web.wasm.opt file-explorer-web.wasm
wasm-tools strip file-explorer-web.wasm -o file-explorer-web.wasm.s
mv file-explorer-web.wasm.s file-explorer-web.wasm
wasm-tools validate file-explorer-web.wasm
echo "Built file-explorer-web.wasm (standalone roc-web-wasm module)"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget file-explorer file-explorer-web.wasm
