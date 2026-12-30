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
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=rummy-500-web.wasm
$WASM_OPT -Os --all-features rummy-500-web.wasm -o rummy-500-web.wasm.opt
mv rummy-500-web.wasm.opt rummy-500-web.wasm
$WASM_TOOLS strip rummy-500-web.wasm -o rummy-500-web.wasm.stripped
mv rummy-500-web.wasm.stripped rummy-500-web.wasm
$WASM_TOOLS validate rummy-500-web.wasm
source ../../../examples/wasm-size-budget.sh
wasm_size_budget rummy-500 rummy-500-web.wasm
