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
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=mexican-train.wasm
$WASM_OPT -Os --all-features mexican-train.wasm -o mexican-train.wasm.opt
mv mexican-train.wasm.opt mexican-train.wasm
$WASM_TOOLS strip mexican-train.wasm -o mexican-train.wasm.stripped
mv mexican-train.wasm.stripped mexican-train.wasm
$WASM_TOOLS validate mexican-train.wasm
