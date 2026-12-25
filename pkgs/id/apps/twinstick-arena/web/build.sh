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
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=twinstick-arena-web.wasm
$WASM_OPT -Os --all-features twinstick-arena-web.wasm -o twinstick-arena-web.wasm.opt
mv twinstick-arena-web.wasm.opt twinstick-arena-web.wasm
$WASM_TOOLS strip twinstick-arena-web.wasm -o twinstick-arena-web.wasm.stripped
mv twinstick-arena-web.wasm.stripped twinstick-arena-web.wasm
$WASM_TOOLS validate twinstick-arena-web.wasm
echo "Built twinstick-arena-web.wasm"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget twinstick-arena twinstick-arena-web.wasm
