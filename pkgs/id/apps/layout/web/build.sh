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

"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=layout-web.wasm
"$WASM_OPT" -Os --all-features layout-web.wasm -o layout-web.wasm.opt
mv layout-web.wasm.opt layout-web.wasm
"$WASM_TOOLS" strip layout-web.wasm -o layout-web.wasm.s
mv layout-web.wasm.s layout-web.wasm
"$WASM_TOOLS" validate layout-web.wasm
echo "Built layout-web.wasm (standalone roc-web-wasm module)"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget layout layout-web.wasm
