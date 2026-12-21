#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export ROC="${ROC:-roc}"
source ../../../examples/roc-toolchain.sh

WASM_TOOLS="${WASM_TOOLS:-wasm-tools}"
WASM_OPT="${WASM_OPT:-wasm-opt}"

"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=default-view.wasm
"$WASM_OPT" -Os --all-features default-view.wasm -o default-view.wasm.opt
mv default-view.wasm.opt default-view.wasm
"$WASM_TOOLS" strip default-view.wasm -o default-view.wasm.s
mv default-view.wasm.s default-view.wasm
"$WASM_TOOLS" validate default-view.wasm
echo "Built default-view.wasm (pure import-free roc-world module)"
