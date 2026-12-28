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
"$ROC" build --no-cache main.roc --target=wasm32 --wasm-memory=8454144 --output=checklist-web.wasm
$WASM_OPT -Os --all-features checklist-web.wasm -o checklist-web.wasm.opt
mv checklist-web.wasm.opt checklist-web.wasm
$WASM_TOOLS strip checklist-web.wasm -o checklist-web.wasm.stripped
mv checklist-web.wasm.stripped checklist-web.wasm
$WASM_TOOLS validate checklist-web.wasm
source ../../../examples/wasm-size-budget.sh
wasm_size_budget checklist checklist-web.wasm
