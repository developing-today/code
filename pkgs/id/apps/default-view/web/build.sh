#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export ROC="${ROC:-roc}"
source ../../../examples/roc-toolchain.sh

WASM_TOOLS="${WASM_TOOLS:-wasm-tools}"
WASM_OPT="${WASM_OPT:-wasm-opt}"

"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=default-view-web.wasm
"$WASM_OPT" -Os --all-features default-view-web.wasm -o default-view-web.wasm.opt
mv default-view-web.wasm.opt default-view-web.wasm
"$WASM_TOOLS" strip default-view-web.wasm -o default-view-web.wasm.s
mv default-view-web.wasm.s default-view-web.wasm
"$WASM_TOOLS" validate default-view-web.wasm
echo "Built default-view-web.wasm (standalone roc-web-wasm module)"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget default-view default-view-web.wasm
