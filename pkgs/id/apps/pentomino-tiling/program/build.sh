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
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=pentomino-tiling.wasm
$WASM_OPT -Os --all-features pentomino-tiling.wasm -o pentomino-tiling.wasm.opt
mv pentomino-tiling.wasm.opt pentomino-tiling.wasm
$WASM_TOOLS strip pentomino-tiling.wasm -o pentomino-tiling.wasm.stripped
mv pentomino-tiling.wasm.stripped pentomino-tiling.wasm
$WASM_TOOLS validate pentomino-tiling.wasm
