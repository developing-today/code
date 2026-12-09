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
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=checklist.wasm
$WASM_OPT -Os --all-features checklist.wasm -o checklist.wasm.opt && mv checklist.wasm.opt checklist.wasm
$WASM_TOOLS strip checklist.wasm -o checklist.wasm.stripped && mv checklist.wasm.stripped checklist.wasm
$WASM_TOOLS validate checklist.wasm
