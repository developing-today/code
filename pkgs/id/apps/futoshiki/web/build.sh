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
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=futoshiki-web.wasm
$WASM_OPT -Os --all-features futoshiki-web.wasm -o futoshiki-web.wasm.opt
mv futoshiki-web.wasm.opt futoshiki-web.wasm
$WASM_TOOLS strip futoshiki-web.wasm -o futoshiki-web.wasm.stripped
mv futoshiki-web.wasm.stripped futoshiki-web.wasm
$WASM_TOOLS validate futoshiki-web.wasm
source ../../../examples/wasm-size-budget.sh
wasm_size_budget futoshiki futoshiki-web.wasm
