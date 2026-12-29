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
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=ohms-led-divider-web.wasm
$WASM_OPT -Os --all-features ohms-led-divider-web.wasm -o ohms-led-divider-web.wasm.opt
mv ohms-led-divider-web.wasm.opt ohms-led-divider-web.wasm
$WASM_TOOLS strip ohms-led-divider-web.wasm -o ohms-led-divider-web.wasm.stripped
mv ohms-led-divider-web.wasm.stripped ohms-led-divider-web.wasm
$WASM_TOOLS validate ohms-led-divider-web.wasm
source ../../../examples/wasm-size-budget.sh
wasm_size_budget ohms-led-divider ohms-led-divider-web.wasm
