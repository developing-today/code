#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export PATH="/home/antigravity/.local/bin:/usr/local/bun/bin:/opt/cargo/bin:/opt/nvm/current/bin:$PATH"
export ROC="${ROC:-roc}"
if [ ! -f ../../../examples/roc-web-wasm/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-web-wasm && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=notebook-web.wasm
wasm-opt -Os --all-features notebook-web.wasm -o notebook-web.wasm.opt
mv notebook-web.wasm.opt notebook-web.wasm
wasm-tools strip notebook-web.wasm -o notebook-web.wasm.s
mv notebook-web.wasm.s notebook-web.wasm
wasm-tools validate notebook-web.wasm
echo "Built notebook-web.wasm (standalone roc-web-wasm module)"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget notebook notebook-web.wasm
