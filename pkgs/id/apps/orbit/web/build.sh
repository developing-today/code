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
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=orbit-web.wasm
$WASM_OPT -Os --all-features orbit-web.wasm -o orbit-web.wasm.opt
mv orbit-web.wasm.opt orbit-web.wasm
$WASM_TOOLS strip orbit-web.wasm -o orbit-web.wasm.stripped
mv orbit-web.wasm.stripped orbit-web.wasm
$WASM_TOOLS validate orbit-web.wasm
echo "Built orbit-web.wasm"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget orbit orbit-web.wasm
