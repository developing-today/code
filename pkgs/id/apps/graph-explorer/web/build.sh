#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export PATH="/home/antigravity/.local/bin:/usr/local/bun/bin:/opt/cargo/bin:/opt/nvm/current/bin:$PATH"
export ROC="${ROC:-roc}"
if [ ! -f ../../../examples/roc-web-wasm/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-web-wasm && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=graph-explorer-web.wasm
wasm-opt -Os --all-features graph-explorer-web.wasm -o graph-explorer-web.wasm.opt
mv graph-explorer-web.wasm.opt graph-explorer-web.wasm
wasm-tools strip graph-explorer-web.wasm -o graph-explorer-web.wasm.s
mv graph-explorer-web.wasm.s graph-explorer-web.wasm
wasm-tools validate graph-explorer-web.wasm
echo "Built graph-explorer-web.wasm (standalone roc-web-wasm module)"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget graph-explorer graph-explorer-web.wasm
