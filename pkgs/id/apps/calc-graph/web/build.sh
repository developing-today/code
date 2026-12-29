#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export PATH="/home/antigravity/.local/bin:/usr/local/bun/bin:/opt/cargo/bin:/opt/nvm/current/bin:$PATH"
export ROC="${ROC:-roc}"
source ../../../examples/roc-toolchain.sh

WASM_TOOLS="${WASM_TOOLS:-wasm-tools}"
WASM_OPT="${WASM_OPT:-wasm-opt}"

if [ ! -f ../../../examples/roc-web-wasm/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-web-wasm && bash ./build-host.sh >/dev/null)
fi

"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=calc-graph-web.wasm
"$WASM_OPT" -Os --all-features calc-graph-web.wasm -o calc-graph-web.wasm.opt
mv calc-graph-web.wasm.opt calc-graph-web.wasm
"$WASM_TOOLS" strip calc-graph-web.wasm -o calc-graph-web.wasm.s
mv calc-graph-web.wasm.s calc-graph-web.wasm
"$WASM_TOOLS" validate calc-graph-web.wasm
echo "Built calc-graph-web.wasm (standalone roc-web-wasm module)"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget calc-graph calc-graph-web.wasm
