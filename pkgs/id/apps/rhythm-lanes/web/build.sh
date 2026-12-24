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
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=rhythm-lanes-web.wasm
$WASM_OPT -Os --all-features rhythm-lanes-web.wasm -o rhythm-lanes-web.wasm.opt
mv rhythm-lanes-web.wasm.opt rhythm-lanes-web.wasm
$WASM_TOOLS strip rhythm-lanes-web.wasm -o rhythm-lanes-web.wasm.stripped
mv rhythm-lanes-web.wasm.stripped rhythm-lanes-web.wasm
$WASM_TOOLS validate rhythm-lanes-web.wasm
echo "Built rhythm-lanes-web.wasm"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget rhythm-lanes rhythm-lanes-web.wasm
