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
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=kakuro-web.wasm
$WASM_OPT -Os --all-features kakuro-web.wasm -o kakuro-web.wasm.opt
mv kakuro-web.wasm.opt kakuro-web.wasm
$WASM_TOOLS strip kakuro-web.wasm -o kakuro-web.wasm.stripped
mv kakuro-web.wasm.stripped kakuro-web.wasm
$WASM_TOOLS validate kakuro-web.wasm
source ../../../examples/wasm-size-budget.sh
wasm_size_budget kakuro kakuro-web.wasm
