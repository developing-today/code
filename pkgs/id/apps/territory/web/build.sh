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
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=territory-web.wasm
$WASM_OPT -Os --all-features territory-web.wasm -o territory-web.wasm.opt
mv territory-web.wasm.opt territory-web.wasm
$WASM_TOOLS strip territory-web.wasm -o territory-web.wasm.stripped
mv territory-web.wasm.stripped territory-web.wasm
$WASM_TOOLS validate territory-web.wasm
echo "Built territory-web.wasm"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget territory territory-web.wasm
