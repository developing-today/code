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
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=orbit.wasm
$WASM_OPT -Os --all-features orbit.wasm -o orbit.wasm.opt
mv orbit.wasm.opt orbit.wasm
$WASM_TOOLS strip orbit.wasm -o orbit.wasm.stripped
mv orbit.wasm.stripped orbit.wasm
$WASM_TOOLS validate orbit.wasm
echo "Built orbit.wasm"
