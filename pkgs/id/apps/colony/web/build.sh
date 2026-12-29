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
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=colony-web.wasm
$WASM_OPT -Os --all-features colony-web.wasm -o colony-web.wasm.opt
mv colony-web.wasm.opt colony-web.wasm
$WASM_TOOLS strip colony-web.wasm -o colony-web.wasm.stripped
mv colony-web.wasm.stripped colony-web.wasm
$WASM_TOOLS validate colony-web.wasm
echo "Built colony-web.wasm"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget colony colony-web.wasm
