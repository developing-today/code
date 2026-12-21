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
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=rhythm-lanes.wasm
$WASM_OPT -Os --all-features rhythm-lanes.wasm -o rhythm-lanes.wasm.opt
mv rhythm-lanes.wasm.opt rhythm-lanes.wasm
$WASM_TOOLS strip rhythm-lanes.wasm -o rhythm-lanes.wasm.stripped
mv rhythm-lanes.wasm.stripped rhythm-lanes.wasm
$WASM_TOOLS validate rhythm-lanes.wasm
echo "Built rhythm-lanes.wasm"
