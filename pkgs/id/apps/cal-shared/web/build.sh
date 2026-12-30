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
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=cal-shared-web.wasm
$WASM_OPT -Os --all-features cal-shared-web.wasm -o cal-shared-web.wasm.opt
mv cal-shared-web.wasm.opt cal-shared-web.wasm
$WASM_TOOLS strip cal-shared-web.wasm -o cal-shared-web.wasm.stripped
mv cal-shared-web.wasm.stripped cal-shared-web.wasm
$WASM_TOOLS validate cal-shared-web.wasm
source ../../../examples/wasm-size-budget.sh
wasm_size_budget cal-shared cal-shared-web.wasm
