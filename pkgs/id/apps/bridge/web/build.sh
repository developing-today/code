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
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=bridge-web.wasm
$WASM_OPT -Os --all-features bridge-web.wasm -o bridge-web.wasm.opt
mv bridge-web.wasm.opt bridge-web.wasm
$WASM_TOOLS strip bridge-web.wasm -o bridge-web.wasm.stripped
mv bridge-web.wasm.stripped bridge-web.wasm
$WASM_TOOLS validate bridge-web.wasm
source ../../../examples/wasm-size-budget.sh
wasm_size_budget bridge bridge-web.wasm
