#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export ROC="${ROC:-roc}"
source ../../../examples/roc-toolchain.sh
WASM_TOOLS="${WASM_TOOLS:-wasm-tools}"
WASM_OPT="${WASM_OPT:-wasm-opt}"
if [ ! -f ../../../examples/roc-world/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-world && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=cells.wasm
$WASM_OPT -Os --all-features cells.wasm -o cells.wasm.opt
mv cells.wasm.opt cells.wasm
$WASM_TOOLS strip cells.wasm -o cells.wasm.stripped
mv cells.wasm.stripped cells.wasm
$WASM_TOOLS validate cells.wasm
echo "Built cells.wasm"
