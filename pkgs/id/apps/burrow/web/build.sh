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
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=burrow-web.wasm
$WASM_OPT -Os --all-features burrow-web.wasm -o burrow-web.wasm.opt
mv burrow-web.wasm.opt burrow-web.wasm
$WASM_TOOLS strip burrow-web.wasm -o burrow-web.wasm.stripped
mv burrow-web.wasm.stripped burrow-web.wasm
$WASM_TOOLS validate burrow-web.wasm
echo "Built burrow-web.wasm"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget burrow burrow-web.wasm
