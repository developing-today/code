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
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=cal-personal-web.wasm
$WASM_OPT -Os --all-features cal-personal-web.wasm -o cal-personal-web.wasm.opt
mv cal-personal-web.wasm.opt cal-personal-web.wasm
$WASM_TOOLS strip cal-personal-web.wasm -o cal-personal-web.wasm.stripped
mv cal-personal-web.wasm.stripped cal-personal-web.wasm
$WASM_TOOLS validate cal-personal-web.wasm
source ../../../examples/wasm-size-budget.sh
wasm_size_budget cal-personal cal-personal-web.wasm
