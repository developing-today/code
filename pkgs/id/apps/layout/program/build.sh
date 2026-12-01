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

"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=layout.wasm
"$WASM_OPT" -Os --all-features layout.wasm -o layout.wasm.opt
mv layout.wasm.opt layout.wasm
"$WASM_TOOLS" strip layout.wasm -o layout.wasm.s
mv layout.wasm.s layout.wasm
"$WASM_TOOLS" validate layout.wasm
echo "Built layout.wasm (pure import-free roc-world module)"
