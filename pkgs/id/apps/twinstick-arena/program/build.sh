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
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=twinstick-arena.wasm
$WASM_OPT -Os --all-features twinstick-arena.wasm -o twinstick-arena.wasm.opt
mv twinstick-arena.wasm.opt twinstick-arena.wasm
$WASM_TOOLS strip twinstick-arena.wasm -o twinstick-arena.wasm.stripped
mv twinstick-arena.wasm.stripped twinstick-arena.wasm
$WASM_TOOLS validate twinstick-arena.wasm
echo "Built twinstick-arena.wasm"
