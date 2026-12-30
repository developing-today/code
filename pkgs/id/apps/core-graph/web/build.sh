#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export ROC="${ROC:-roc}"
source ../../../examples/roc-toolchain.sh
if [ ! -f ../../../examples/roc-web-wasm/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-web-wasm && bash ./build-host.sh >/dev/null)
fi
"$ROC" build --no-cache main.roc --target=wasm32 --wasm-memory=8454144 --output=core-graph-web.wasm
wasm-opt -Os --all-features core-graph-web.wasm -o core-graph-web.wasm.opt
mv core-graph-web.wasm.opt core-graph-web.wasm
wasm-tools strip core-graph-web.wasm -o core-graph-web.wasm.s
mv core-graph-web.wasm.s core-graph-web.wasm
wasm-tools validate core-graph-web.wasm
echo "Built core-graph-web.wasm (standalone roc-web-wasm module)"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget core-graph core-graph-web.wasm
