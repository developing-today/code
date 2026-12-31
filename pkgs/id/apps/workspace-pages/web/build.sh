#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export PATH="/home/antigravity/.local/bin:/usr/local/bun/bin:/opt/cargo/bin:/opt/nvm/current/bin:$PATH"
export ROC="${ROC:-roc}"
if [ ! -f ../../../examples/roc-web-wasm/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-web-wasm && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=workspace-pages-web.wasm
wasm-opt -Os --all-features workspace-pages-web.wasm -o workspace-pages-web.wasm.opt
mv workspace-pages-web.wasm.opt workspace-pages-web.wasm
wasm-tools strip workspace-pages-web.wasm -o workspace-pages-web.wasm.s
mv workspace-pages-web.wasm.s workspace-pages-web.wasm
wasm-tools validate workspace-pages-web.wasm
echo "Built workspace-pages-web.wasm (standalone roc-web-wasm module)"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget workspace-pages workspace-pages-web.wasm
