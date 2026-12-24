#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export PATH="/home/antigravity/.local/bin:/usr/local/bun/bin:/opt/cargo/bin:/opt/nvm/current/bin:$PATH"
export ROC="${ROC:-roc}"
if [ ! -f ../../../examples/roc-web-wasm/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-web-wasm && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=phpbb-web.wasm
wasm-opt -Os --all-features phpbb-web.wasm -o phpbb-web.wasm.opt
mv phpbb-web.wasm.opt phpbb-web.wasm
wasm-tools strip phpbb-web.wasm -o phpbb-web.wasm.s
mv phpbb-web.wasm.s phpbb-web.wasm
wasm-tools validate phpbb-web.wasm
echo "Built phpbb-web.wasm (standalone roc-web-wasm module)"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget phpbb phpbb-web.wasm
