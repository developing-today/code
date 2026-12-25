#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export ROC="${ROC:-roc}"
source ../../../examples/roc-toolchain.sh
WASM_TOOLS="${WASM_TOOLS:-wasm-tools}"
WASM_OPT="${WASM_OPT:-wasm-opt}"
if [ ! -f ../../../examples/roc-web-wasm/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-web-wasm && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=cells-web.wasm
$WASM_OPT -Os --all-features cells-web.wasm -o cells-web.wasm.opt
mv cells-web.wasm.opt cells-web.wasm
$WASM_TOOLS strip cells-web.wasm -o cells-web.wasm.stripped
mv cells-web.wasm.stripped cells-web.wasm
$WASM_TOOLS validate cells-web.wasm
echo "Built cells-web.wasm"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget cells cells-web.wasm
