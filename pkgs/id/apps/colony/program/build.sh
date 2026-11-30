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
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=colony.wasm
$WASM_OPT -Os --all-features colony.wasm -o colony.wasm.opt
mv colony.wasm.opt colony.wasm
$WASM_TOOLS strip colony.wasm -o colony.wasm.stripped
mv colony.wasm.stripped colony.wasm
$WASM_TOOLS validate colony.wasm
echo "Built colony.wasm"
