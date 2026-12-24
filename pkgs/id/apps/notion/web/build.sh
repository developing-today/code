#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export PATH="/home/antigravity/.local/bin:/usr/local/bun/bin:/opt/cargo/bin:/opt/nvm/current/bin:$PATH"
export ROC="${ROC:-roc}"
if [ ! -f ../../../examples/roc-web-wasm/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-web-wasm && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=notion-web.wasm
wasm-opt -Os --all-features notion-web.wasm -o notion-web.wasm.opt
mv notion-web.wasm.opt notion-web.wasm
wasm-tools strip notion-web.wasm -o notion-web.wasm.s
mv notion-web.wasm.s notion-web.wasm
wasm-tools validate notion-web.wasm
echo "Built notion-web.wasm (standalone roc-web-wasm module)"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget notion notion-web.wasm
