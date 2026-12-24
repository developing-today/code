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
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=pentomino-tiling-web.wasm
$WASM_OPT -Os --all-features pentomino-tiling-web.wasm -o pentomino-tiling-web.wasm.opt
mv pentomino-tiling-web.wasm.opt pentomino-tiling-web.wasm
$WASM_TOOLS strip pentomino-tiling-web.wasm -o pentomino-tiling-web.wasm.stripped
mv pentomino-tiling-web.wasm.stripped pentomino-tiling-web.wasm
$WASM_TOOLS validate pentomino-tiling-web.wasm
source ../../../examples/wasm-size-budget.sh
wasm_size_budget pentomino-tiling pentomino-tiling-web.wasm
