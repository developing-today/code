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
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=fifteen-puzzle.wasm
$WASM_OPT -Os --all-features fifteen-puzzle.wasm -o fifteen-puzzle.wasm.opt
mv fifteen-puzzle.wasm.opt fifteen-puzzle.wasm
$WASM_TOOLS strip fifteen-puzzle.wasm -o fifteen-puzzle.wasm.stripped
mv fifteen-puzzle.wasm.stripped fifteen-puzzle.wasm
$WASM_TOOLS validate fifteen-puzzle.wasm
