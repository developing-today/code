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
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=basalt-borough.wasm
$WASM_OPT -Os --all-features basalt-borough.wasm -o basalt-borough.wasm.opt
mv basalt-borough.wasm.opt basalt-borough.wasm
$WASM_TOOLS strip basalt-borough.wasm -o basalt-borough.wasm.stripped
mv basalt-borough.wasm.stripped basalt-borough.wasm
$WASM_TOOLS validate basalt-borough.wasm
echo "Built basalt-borough.wasm"
